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

use chrono::Utc;
use futures::channel::mpsc;
use minotari_app_grpc::tari_rpc::{
    self,
    ReadinessStatus,
    readiness_status::{State, Status as ReadinessStatusEnum},
};
use tokio::sync::watch;
use tonic::{Request, Response, Status};
pub struct ReadinessGrpcServer {
    readiness_service: ReadinessService,
}

fn default_readiness_status() -> ReadinessStatus {
    ReadinessStatus {
        status: Some(ReadinessStatusEnum::State(State::NotReady.into())),
        timestamp: Utc::now().timestamp_millis() as u64,
    }
}

pub struct ReadinessService {
    readiness_rx: watch::Receiver<ReadinessStatus>,
}

pub struct ReadinessStatusHandler {
    pub readiness_tx: watch::Sender<ReadinessStatus>,
}

impl ReadinessStatusHandler {
    pub fn send_readiness_status(&self, status_state: State) {
        let status = ReadinessStatus {
            status: Some(ReadinessStatusEnum::State(status_state.into())),
            timestamp: Utc::now().timestamp_millis() as u64,
        };
        let _unused = self.readiness_tx.send(status);
    }
}

impl ReadinessService {
    pub fn new() -> (Self, ReadinessStatusHandler) {
        let (readiness_tx, readiness_rx) = watch::channel(default_readiness_status());
        let handler = ReadinessStatusHandler {
            readiness_tx: readiness_tx.clone(),
        };
        (Self { readiness_rx }, handler)
    }

    pub fn get_status(&self) -> ReadinessStatus {
        *self.readiness_rx.borrow()
    }
}

impl ReadinessGrpcServer {
    pub fn new() -> (Self, ReadinessStatusHandler) {
        let (readiness_service, handler) = ReadinessService::new();
        (Self { readiness_service }, handler)
    }

    fn get_not_available_status(&self) -> Status {
        Status::unavailable("Node is not available. Initializing...")
    }
}

#[tonic::async_trait]
impl tari_rpc::base_node_server::BaseNode for ReadinessGrpcServer {
    type GetPeersStream = mpsc::Receiver<Result<tari_rpc::GetPeersResponse, Status>>;

    async fn get_network_state(
        &self,
        _request: Request<tari_rpc::GetNetworkStateRequest>,
    ) -> Result<Response<tari_rpc::GetNetworkStateResponse>, Status> {
        let status = self.readiness_service.get_status();
        let response = tari_rpc::GetNetworkStateResponse {
            metadata: None,
            initial_sync_achieved: false,
            base_node_state: tari_rpc::BaseNodeState::StartUp.into(),
            network_silence: false,
            failed_checkpoints: false,
            reward: 0,
            monero_randomx_estimated_hash_rate: 0,
            num_connections: 0,
            liveness_results: Vec::new(),
            readiness_status: status.into(),
        };
        Ok(Response::new(response))
    }

    async fn get_network_status(
        &self,
        _: Request<tari_rpc::Empty>,
    ) -> Result<Response<tari_rpc::NetworkStatusResponse>, Status> {
        Err(self.get_not_available_status())
    }

    async fn get_version(
        &self,
        _request: Request<tari_rpc::Empty>,
    ) -> Result<Response<tari_rpc::BaseNodeGetVersionResponse>, Status> {
        Err(self.get_not_available_status())
    }

    async fn get_peers(
        &self,
        _request: Request<tari_rpc::GetPeersRequest>,
    ) -> Result<Response<Self::GetPeersStream>, Status> {
        Err(self.get_not_available_status())
    }

    async fn identify(&self, _request: Request<tari_rpc::Empty>) -> Result<Response<tari_rpc::NodeIdentity>, Status> {
        Err(self.get_not_available_status())
    }

    async fn list_connected_peers(
        &self,
        _request: Request<tari_rpc::Empty>,
    ) -> Result<Response<tari_rpc::ListConnectedPeersResponse>, Status> {
        Err(self.get_not_available_status())
    }

    async fn get_view_tags(
        &self,
        _request: Request<tari_rpc::GetViewTagsRequest>,
    ) -> Result<Response<tari_rpc::GetViewTagsResponse>, Status> {
        Err(self.get_not_available_status())
    }

    async fn get_agc_block_template(
        &self,
        _request: Request<super::agc_blocks::ProtoCoinbase>,
    ) -> Result<Response<super::agc_blocks::ProtoTemplate>, Status> {
        Err(self.get_not_available_status())
    }

    async fn submit_agc_block(
        &self,
        _request: Request<super::agc_blocks::ProtoBlock>,
    ) -> Result<Response<tari_rpc::AgcSubmitResponse>, Status> {
        Err(self.get_not_available_status())
    }

    async fn submit_agc_item(
        &self,
        _request: Request<tari_rpc::SubmitAgcItemRequest>,
    ) -> Result<Response<tari_rpc::SubmitAgcItemResponse>, Status> {
        Err(self.get_not_available_status())
    }

    async fn submit_agc_checkpoint(
        &self,
        _request: Request<tari_rpc::SubmitAgcCheckpointRequest>,
    ) -> Result<Response<tari_rpc::SubmitAgcCheckpointResponse>, Status> {
        Err(self.get_not_available_status())
    }

    async fn submit_agc_payment(
        &self,
        _request: Request<tari_rpc::SubmitAgcPaymentRequest>,
    ) -> Result<Response<tari_rpc::SubmitAgcPaymentResponse>, Status> {
        Err(self.get_not_available_status())
    }

    async fn get_agc_payment_status(
        &self,
        _request: Request<tari_rpc::AgcPaymentStatusRequest>,
    ) -> Result<Response<tari_rpc::AgcPaymentStatusResponse>, Status> {
        Err(self.get_not_available_status())
    }

    async fn get_agc_city_counter(
        &self,
        _request: Request<tari_rpc::AgcCityCounterRequest>,
    ) -> Result<Response<tari_rpc::AgcCityCounterResponse>, Status> {
        Err(self.get_not_available_status())
    }

    async fn get_agc_city_counters(
        &self,
        _request: Request<tari_rpc::AgcCityCountersRequest>,
    ) -> Result<Response<tari_rpc::AgcCityCountersResponse>, Status> {
        Err(self.get_not_available_status())
    }

    async fn get_agc_foundation(
        &self,
        _request: Request<tari_rpc::AgcFoundationRequest>,
    ) -> Result<Response<tari_rpc::AgcFoundationResponse>, Status> {
        Err(self.get_not_available_status())
    }

    async fn get_agc_city_key(
        &self,
        _request: Request<tari_rpc::AgcCityKeyRequest>,
    ) -> Result<Response<tari_rpc::AgcCityKeyResponse>, Status> {
        Err(self.get_not_available_status())
    }

    async fn get_agc_term(
        &self,
        _request: Request<tari_rpc::AgcTermRequest>,
    ) -> Result<Response<tari_rpc::AgcTermResponse>, Status> {
        Err(self.get_not_available_status())
    }

    async fn get_agc_public_notes(
        &self,
        _request: Request<tari_rpc::AgcPublicNotesRequest>,
    ) -> Result<Response<tari_rpc::AgcPublicNotesResponse>, Status> {
        Err(self.get_not_available_status())
    }

    async fn get_agc_header_range(
        &self,
        _request: Request<tari_rpc::AgcHeaderRangeRequest>,
    ) -> Result<Response<tari_rpc::AgcHeaderRangeResponse>, Status> {
        Err(self.get_not_available_status())
    }

    async fn get_agc_founder_checkpoint(
        &self,
        _request: Request<tari_rpc::GetAgcFounderCheckpointRequest>,
    ) -> Result<Response<tari_rpc::GetAgcFounderCheckpointResponse>, Status> {
        Err(self.get_not_available_status())
    }

    async fn get_agc_block_range(
        &self,
        _request: Request<tari_rpc::AgcRangeRequest>,
    ) -> Result<Response<tari_rpc::AgcRangeResponse>, Status> {
        Err(self.get_not_available_status())
    }

    async fn get_agc_tip(
        &self,
        _request: Request<tari_rpc::AgcTipRequest>,
    ) -> Result<Response<tari_rpc::AgcTipResponse>, Status> {
        Err(self.get_not_available_status())
    }

    async fn get_agc_chain_health(
        &self,
        _request: Request<tari_rpc::AgcChainHealthRequest>,
    ) -> Result<Response<tari_rpc::AgcChainHealthResponse>, Status> {
        Err(self.get_not_available_status())
    }

    async fn get_agc_encrypted_outputs(
        &self,
        _request: Request<tari_rpc::AgcEncryptedOutputsRequest>,
    ) -> Result<Response<tari_rpc::AgcEncryptedOutputsResponse>, Status> {
        Err(self.get_not_available_status())
    }

    async fn get_agc_ciphertexts(
        &self,
        _request: Request<tari_rpc::AgcCiphertextsRequest>,
    ) -> Result<Response<tari_rpc::AgcCiphertextsResponse>, Status> {
        Err(self.get_not_available_status())
    }

}

#[cfg(test)]
mod tests {
    use super::*;

    /// Story 2.6t (D-121 section 3.2e): the legacy database's migration channel is gone, so `get_status` is the readiness status
    /// and nothing else. Before, the channel always held `DatabaseStats::default()` (timestamp 0), which never beat a readiness
    /// timestamp, so this is the behaviour that was already served.
    #[test]
    fn get_status_returns_exactly_what_send_readiness_status_sent() {
        let (service, handler) = ReadinessService::new();
        assert_eq!(
            service.get_status().status,
            Some(ReadinessStatusEnum::State(State::NotReady.into())),
            "before anything is sent, the default (NotReady) status"
        );
        for state in [State::BuildingContextBlockchain, State::BuildingContextBootstrap, State::ChainStateStuck] {
            handler.send_readiness_status(state);
            let got = service.get_status();
            assert_eq!(got.status, Some(ReadinessStatusEnum::State(state.into())), "state {state:?}");
            assert!(got.timestamp > 0, "the timestamp the handler stamped comes back with it");
            assert_eq!(got, *service.readiness_rx.borrow(), "and it is the very value the channel holds");
        }
    }
}
