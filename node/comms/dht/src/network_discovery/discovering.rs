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

use std::{collections::HashSet, convert::TryInto};

use futures::{Stream, StreamExt, stream::FuturesUnordered};
use log::*;
use tari_comms::{
    PeerConnection,
    RefKind,
    connectivity::ConnectivityError,
    peer_manager::{NodeId, Peer, PeerId, peer_source_key},
    protocol::rpc::{ClientStreaming, RpcError},
    types::CommsPublicKey,
};
use tari_utilities::hex::Hex;

use super::{
    NetworkDiscoveryError,
    close_if_unused,
    on_connect::PEER_SYNC_TIMEOUT,
    state_machine::{
        DhtNetworkDiscoveryRoundInfo,
        DiscoveryParams,
        DiscoveryPhase,
        NetworkDiscoveryContext,
        StateEvent,
    },
};
use crate::{
    DhtConfig,
    actor::OffenceSeverity,
    peer_validator::PeerValidator,
    proto::rpc::{GetPeersRequest, GetPeersResponse},
    rpc,
    rpc::{DhtClient, UnvalidatedPeerInfo},
};

const LOG_TARGET: &str = "comms::dht::network_discovery";

/// How many claims that only a broken or hostile node could produce a sync peer may relay in one
/// round before the round is aborted and the sync peer banned.
///
/// A peer that is behind NAT or misconfigured is common and costs nothing to skip, so those claims
/// are not counted here. A forged signature or a malformed multiaddress is not something an honest
/// relay produces, and without a bound a sync peer could burn the whole per-round budget on them.
const MAX_HOSTILE_RELAYED_CLAIMS: usize = 5;

/// Classifies a failure to add a single peer that a sync peer relayed to us.
///
/// Returns `None` when the failure is not about the relayed claim at all (storage, connectivity) and
/// the round therefore cannot continue. Otherwise the round continues without this peer, and the
/// boolean says whether the sync peer relayed something only a broken or hostile node would produce.
fn classify_relay_failure(err: &NetworkDiscoveryError) -> Option<bool> {
    match err {
        NetworkDiscoveryError::PeerValidationError(err) => Some(err.is_ban_offence()),
        _ => None,
    }
}

#[derive(Debug)]
pub(super) struct Discovering {
    params: DiscoveryParams,
    context: NetworkDiscoveryContext,
    stats: DhtNetworkDiscoveryRoundInfo,
}

impl Discovering {
    pub fn new(params: DiscoveryParams, context: NetworkDiscoveryContext) -> Self {
        Self {
            params,
            context,
            stats: Default::default(),
        }
    }

    async fn initialize(&mut self) -> Result<(), NetworkDiscoveryError> {
        if self.params.peers.is_empty() {
            return Err(NetworkDiscoveryError::NoSyncPeers);
        }

        // Set discovery phase and rounds information
        self.stats.phase = DiscoveryPhase::General;

        Ok(())
    }

    async fn find_by_public_key(&self, public_key: CommsPublicKey) -> Result<Option<Peer>, NetworkDiscoveryError> {
        Ok(self.context.peer_manager.find_by_public_key(&public_key).await?)
    }

    async fn add_peer(&self, peer: Peer, source: &str) -> Result<PeerId, NetworkDiscoveryError> {
        Ok(self
            .context
            .peer_manager
            .add_or_update_peer_from_source(peer, source.to_string())
            .await?)
    }

    pub async fn next_event(&mut self) -> StateEvent {
        debug!(
            target: LOG_TARGET,
            "Discovering: Starting network discovery with params {}", self.params
        );

        if let Err(err) = self.initialize().await {
            return err.into();
        }

        let mut dial_stream = self.dial_all_candidates();
        while let Some(result) = dial_stream.next().await {
            match result {
                Ok(conn) => {
                    let peer_node_id = conn.peer_node_id().clone();
                    self.stats.sync_peers.push(peer_node_id.clone());
                    debug!(target: LOG_TARGET, "Discovering: Attempting to sync from peer `{peer_node_id}`" );

                    if self.request_from_peers(conn).await.is_ok() {
                        self.stats.num_succeeded = self.stats.num_succeeded.saturating_add(1);
                    }
                },
                Err(err) => {
                    debug!(target: LOG_TARGET, "Discovering: Failed to connect to sync peer candidate: {err}");
                },
            }
        }

        if self.stats.num_succeeded == 0 && !self.stats.sync_peers.is_empty() {
            warn!(
                target: LOG_TARGET,
                "Discovering: Round completed with 0/{} successful peer syncs",
                self.stats.sync_peers.len(),
            );
        } else {
            debug!(
                target: LOG_TARGET,
                "Discovering: Round completed with {}/{} successful peer syncs",
                self.stats.num_succeeded,
                self.stats.sync_peers.len(),
            );
        }

        StateEvent::DiscoveryComplete(self.stats.clone())
    }

    async fn request_from_peers(&mut self, mut conn: PeerConnection) -> Result<(), NetworkDiscoveryError> {
        if !conn.is_connected() {
            debug!(
                target: LOG_TARGET,
                "Discovering: Skipping sync peer '{}' because connection is no longer active",
                conn.peer_node_id(),
            );
            return Err(NetworkDiscoveryError::PeerConnectionClosed {
                peer: conn.peer_node_id().to_hex(),
                reason: "Connection closed before RPC connect".to_string(),
            });
        }

        let rpc_connect_timeout = self.config().network_discovery.bootstrap_rpc_connect_timeout;
        let client = match tokio::time::timeout(rpc_connect_timeout, conn.connect_rpc::<DhtClient>()).await {
            Ok(Ok(client)) => client,
            Ok(Err(e)) => {
                warn!(
                    target: LOG_TARGET,
                    "Discovering: Failed to connect RPC client to sync peer {}: {}",
                    conn.peer_node_id(),
                    e
                );
                let _unused = close_if_unused(
                    &mut self.context.connectivity,
                    &mut conn,
                    "Discovering RPC connect failed",
                )
                .await;
                return Err(e.into());
            },
            Err(_) => {
                // the peer most likely is not online or has an old address.
                debug!(
                    target: LOG_TARGET,
                    "Discovering: RPC connect_rpc to sync peer '{}' timed out after {:?}",
                    conn.peer_node_id(),
                    rpc_connect_timeout,
                );
                let _unused = close_if_unused(
                    &mut self.context.connectivity,
                    &mut conn,
                    "Discovering RPC connect timeout",
                )
                .await;
                return Err(NetworkDiscoveryError::Timeout {
                    operation: "connect_rpc".to_string(),
                    peer: conn.peer_node_id().to_hex(),
                    duration: format!("{rpc_connect_timeout:.2?}"),
                });
            },
        };

        trace!(
            target: LOG_TARGET,
            "Discovering: Successfully connected RPC client to sync peer '{}'",
            conn.peer_node_id()
        );

        let peer_node_id = conn.peer_node_id().clone();

        debug!(
            target: LOG_TARGET,
            "Discovering: Established RPC connection to sync peer `{peer_node_id}`"
        );
        let source = peer_source_key(conn.address(), &peer_node_id);
        // The per-row timeout alone lets a peer send one row just inside it, for as many rows as were asked for
        let result = tokio::time::timeout(PEER_SYNC_TIMEOUT, self.request_peers(&peer_node_id, client, &source))
            .await
            .unwrap_or_else(|_| {
                Err(NetworkDiscoveryError::Timeout {
                    operation: "discovering_sync".to_string(),
                    peer: peer_node_id.to_hex(),
                    duration: format!("{PEER_SYNC_TIMEOUT:.0?}"),
                })
            });
        let result = self.ban_on_offence(peer_node_id, result).await;
        let _unused = close_if_unused(&mut self.context.connectivity, &mut conn, "Discovering sync complete").await;

        result
    }

    async fn get_stream(
        &mut self,
        mut client: rpc::DhtClient,
        sync_peer: &NodeId,
    ) -> Result<ClientStreaming<GetPeersResponse>, NetworkDiscoveryError> {
        let rpc_get_peers_stream_timeout = self.config().network_discovery.bootstrap_rpc_get_peers_stream_timeout;
        let peer_stream = tokio::time::timeout(
            rpc_get_peers_stream_timeout,
            client.get_peers(GetPeersRequest {
                n: self.params.num_peers_to_request,
                include_clients: false,
                max_claims: self.config().max_permitted_peer_claims.try_into().unwrap_or_else(|_| {
                    error!(
                        target: LOG_TARGET,
                        "Discovering: Node configured to accept more than u32::MAX claims per peer"
                    );
                    u32::MAX
                }),
                max_addresses_per_claim: self
                    .config()
                    .peer_validator_config
                    .max_permitted_peer_addresses_per_claim
                    .try_into()
                    .unwrap_or_else(|_| {
                        error!(
                            target: LOG_TARGET,
                            "Discovering: Node configured to accept more than u32::MAX addresses per claim"
                        );
                        u32::MAX
                    }),
            }),
        )
        .await
        .map_err(|_| {
            error!(
                target: LOG_TARGET,
                "Discovering: RPC get_peers from sync peer '{sync_peer}' timed out after {rpc_get_peers_stream_timeout:?}"
            );
            NetworkDiscoveryError::Timeout {
                operation: "get_peers".to_string(),
                peer: sync_peer.to_hex(),
                duration: format!("{rpc_get_peers_stream_timeout:.2?}"),
            }
        })?
        .inspect_err(|e| {
            error!(
                target: LOG_TARGET,
                "Discovering: Failed to initiate get_peers stream from sync peer '{sync_peer}': {e}. This sync peer will be \
                skipped."
            );
        })?;

        debug!(
            target: LOG_TARGET,
            "Discovering: Successfully initiated get_peers stream from sync peer '{sync_peer}'"

        );

        Ok(peer_stream)
    }

    async fn get_peer_response(
        &mut self,
        stream: &mut ClientStreaming<GetPeersResponse>,
        sync_peer: &NodeId,
    ) -> Result<Option<Result<GetPeersResponse, RpcError>>, NetworkDiscoveryError> {
        let rpc_streaming_timeout = self.config().network_discovery.bootstrap_rpc_streaming_timeout;

        tokio::time::timeout(rpc_streaming_timeout, stream.next())
            .await
            .map_err(|_| {
                error!(
                    target: LOG_TARGET,
                    "Discovering: RPC get_peer_response from stream '{sync_peer}' timed out after {rpc_streaming_timeout:?}"
                );
                NetworkDiscoveryError::Timeout {
                    operation: "get_peer_response".to_string(),
                    peer: sync_peer.to_hex(),
                    duration: format!("{rpc_streaming_timeout:.2?}"),
                }
            })
    }

    async fn request_peers(
        &mut self,
        sync_peer: &NodeId,
        client: rpc::DhtClient,
        source: &str,
    ) -> Result<(), NetworkDiscoveryError> {
        debug!(
            target: LOG_TARGET,
            "Discovering: Requesting {} peers from `{}`",
            self.params.num_peers_to_request,
            sync_peer
        );
        let mut stream = self.get_stream(client, sync_peer).await?;
        let mut counter = 0u32;
        let mut hostile_claims = 0usize;
        #[allow(clippy::mutable_key_type)]
        let mut peers_received = HashSet::new();
        while let Some(resp) = self.get_peer_response(&mut stream, sync_peer).await? {
            counter = counter.saturating_add(1);
            if counter > self.params.num_peers_to_request {
                warn!(target: LOG_TARGET, "Discovering: Sync peer `{sync_peer}` sent more peers than we requested.");
                return Err(NetworkDiscoveryError::TooManyPeersReceived);
            }
            let GetPeersResponse { peer } = resp.map_err(|err| {
                warn!(
                    target: LOG_TARGET,
                    "Discovering: Sync peer `{sync_peer}` sent an error response: {err:?}"
                );
                NetworkDiscoveryError::from_stream_error(err)
            })?;
            let peer = peer
                .ok_or_else(|| NetworkDiscoveryError::EmptyPeerMessageReceived)
                .inspect_err(|err| {
                    warn!(
                        target: LOG_TARGET,
                        "Discovering: Sync peer `{sync_peer}` sent an empty peer message: {err:?}"
                    );
                })?;
            // A record that does not convert may come from a newer version (an unknown address protocol or
            // feature bit), so it is skipped without counting against the sync peer
            let new_peer: UnvalidatedPeerInfo = match peer.try_into() {
                Ok(new_peer) => new_peer,
                Err(err) => {
                    debug!(
                        target: LOG_TARGET,
                        "Discovering: Skipping peer relayed by sync peer `{sync_peer}` that does not convert: {err:?}"
                    );
                    continue;
                },
            };

            if !peers_received.insert(new_peer.public_key.clone()) {
                let err = NetworkDiscoveryError::DuplicatePeerReceived;
                warn!(target: LOG_TARGET, "Discovering: Sync peer `{sync_peer}` sent duplicate peer: {err:?}");
                return Err(err);
            }
            match self.validate_and_add_peer(new_peer, source).await {
                Ok(()) => {},
                Err(err) => match classify_relay_failure(&err) {
                    // A sync peer merely relays signed claims. Skip a bad or unusable claim without
                    // truncating the rest of the stream; otherwise the same entry can permanently
                    // block every subsequent peer in each discovery round.
                    Some(is_offence) => {
                        if is_offence {
                            hostile_claims = hostile_claims.saturating_add(1);
                        }
                        warn!(
                            target: LOG_TARGET,
                            "Discovering: Skipping peer relayed by sync peer `{sync_peer}` after validation failed \
                             (hostile: {is_offence}): {err:?}"
                        );
                        // Relaying the occasional unusable claim is normal - relaying claims that
                        // only a broken or hostile node could produce is not, and skipping them
                        // must not be free.
                        if hostile_claims > MAX_HOSTILE_RELAYED_CLAIMS {
                            warn!(
                                target: LOG_TARGET,
                                "Discovering: Sync peer `{sync_peer}` relayed more than {MAX_HOSTILE_RELAYED_CLAIMS} \
                                 unusable peer claims."
                            );
                            return Err(NetworkDiscoveryError::TooManyInvalidPeersReceived);
                        }
                    },
                    None => {
                        warn!(
                            target: LOG_TARGET,
                            "Discovering: Failed to add peer from sync peer `{sync_peer}`: {err:?}"
                        );
                        return Err(err);
                    },
                },
            }
        }

        Ok(())
    }

    pub(super) async fn validate_and_add_peer(
        &mut self,
        new_peer: UnvalidatedPeerInfo,
        source: &str,
    ) -> Result<(), NetworkDiscoveryError> {
        let node_id = NodeId::from_public_key(&new_peer.public_key);
        if self.context.node_identity.node_id() == &node_id {
            debug!(target: LOG_TARGET, "Discovering: Received our own node from peer sync. Ignoring.");
            return Ok(());
        }

        let maybe_existing_peer = self.find_by_public_key(new_peer.public_key.clone()).await?;
        let peer_exists = maybe_existing_peer.is_some();

        let peer_validator = PeerValidator::new(self.config());
        match peer_validator.validate_peer(new_peer, maybe_existing_peer) {
            Ok(valid_peer) => {
                if peer_exists {
                    self.stats.num_duplicate_peers = self.stats.num_duplicate_peers.saturating_add(1);
                } else {
                    self.stats.num_new_peers = self.stats.num_new_peers.saturating_add(1);
                }
                self.add_peer(valid_peer, source).await?;
                Ok(())
            },
            Err(err) => Err(err.into()),
        }
    }

    async fn ban_on_offence<T>(
        &mut self,
        peer: NodeId,
        result: Result<T, NetworkDiscoveryError>,
    ) -> Result<T, NetworkDiscoveryError> {
        match result {
            Ok(t) => Ok(t),
            Err(err) => {
                if let Some(severity) = offence_severity(&err) {
                    self.ban_peer(peer, severity, &err).await;
                }
                Err(err)
            },
        }
    }

    async fn ban_peer<T: ToString>(&mut self, peer: NodeId, severity: OffenceSeverity, err: T) {
        match self
            .context
            .connectivity
            .ban_peer_until(
                peer.clone(),
                self.config().ban_duration_from_severity(severity),
                err.to_string(),
            )
            .await
        {
            Ok(_) => {
                warn!(
                    target: LOG_TARGET,
                    "Discovering: Banned peer `{}` for {:.2?} due to '{}'",
                    peer, self.config().ban_duration_from_severity(severity), err.to_string()
                );
            },
            Err(e) => {
                warn!(
                    target: LOG_TARGET,
                    "Discovering: Failed to ban peer `{peer}`: {e}"
                );
            },
        }
    }

    fn config(&self) -> &DhtConfig {
        &self.context.config
    }

    fn dial_all_candidates(&self) -> impl Stream<Item = Result<PeerConnection, ConnectivityError>> + 'static {
        let pending_dials = self
            .params
            .peers
            .iter()
            .map(|peer| {
                let connectivity = self.context.connectivity.clone();
                let peer = peer.clone();
                async move { connectivity.dial_peer(peer, RefKind::Weak).await }
            })
            .collect::<FuturesUnordered<_>>();

        debug!(
            target: LOG_TARGET,
            "Discovering: Dialing {} candidate peer(s) for peer sync",
            pending_dials.len()
        );
        pending_dials
    }
}

/// The ban severity an error earns its sync peer, if any
fn offence_severity(err: &NetworkDiscoveryError) -> Option<OffenceSeverity> {
    match err {
        NetworkDiscoveryError::EmptyPeerMessageReceived |
        NetworkDiscoveryError::DuplicatePeerReceived |
        NetworkDiscoveryError::TooManyPeersReceived |
        NetworkDiscoveryError::TooManyInvalidPeersReceived => Some(OffenceSeverity::High),
        // The peer hung up in the middle of its answer. An honest one does that when it stops, or when it gives the
        // session to somebody else.
        NetworkDiscoveryError::RpcError(RpcError::ServerClosedRequest) => None,
        NetworkDiscoveryError::RpcError(rpc_err) if rpc_err.is_caused_by_server() => Some(OffenceSeverity::High),
        NetworkDiscoveryError::RpcStatus(status) if !status.is_ok() => Some(OffenceSeverity::Low),
        // Other errors - no banning needed
        NetworkDiscoveryError::RpcStatus(_) |
        NetworkDiscoveryError::NoSyncPeers |
        NetworkDiscoveryError::PeerManagerError(_) |
        NetworkDiscoveryError::RpcError(_) |
        NetworkDiscoveryError::ConnectivityError(_) |
        NetworkDiscoveryError::PeerValidationError(_) |
        NetworkDiscoveryError::JoinError(_) |
        NetworkDiscoveryError::Timeout { .. } |
        NetworkDiscoveryError::PeerConnectionClosed { .. } => None,
    }
}

#[cfg(test)]
mod test {
    use std::{sync::Arc, time::Duration};

    use tari_comms::{
        peer_manager::{NodeId, PeerFeatures, PeerManagerError},
        peer_validator::PeerValidatorError,
        protocol::{
            ProtocolId,
            rpc::{NamedProtocolService, Request, RpcStatus, Streaming, mock::MockRpcServer},
        },
        test_utils::{mocks::create_connectivity_mock, node_identity::build_node_identity},
    };
    use tokio::{
        sync::{RwLock, broadcast, mpsc},
        time,
    };

    use super::*;
    use crate::{
        BootstrapMethod,
        peer_validator::DhtPeerValidatorError,
        rpc::DhtRpcService,
        test_utils::build_peer_manager,
    };

    fn validation_error(err: PeerValidatorError) -> NetworkDiscoveryError {
        DhtPeerValidatorError::ValidatorError(err).into()
    }

    #[test]
    fn a_bad_get_peers_stream_item_is_a_high_offence_but_a_status_stays_low() {
        let over_budget = NetworkDiscoveryError::from_stream_error(RpcError::DecodeBudgetExceeded { items: 2, max: 1 });
        assert!(matches!(offence_severity(&over_budget), Some(OffenceSeverity::High)));

        let undecodable =
            NetworkDiscoveryError::from_stream_error(RpcError::DecodeError(prost::DecodeError::new("bad item")));
        assert!(matches!(offence_severity(&undecodable), Some(OffenceSeverity::High)));

        let status = NetworkDiscoveryError::from_stream_error(RpcError::RequestFailed(RpcStatus::bad_request("no")));
        assert!(matches!(status, NetworkDiscoveryError::RpcStatus(_)));
        assert!(matches!(offence_severity(&status), Some(OffenceSeverity::Low)));
    }

    /// Seen on a starting network: the connection closed between the handshake and the first request, and the honest
    /// peer was banned for ten minutes.
    #[test]
    fn a_connection_that_broke_under_our_request_is_no_offence() {
        let broken = std::io::Error::new(std::io::ErrorKind::BrokenPipe, "connection is closed");
        let err = NetworkDiscoveryError::from_stream_error(RpcError::Io(broken));
        assert!(offence_severity(&err).is_none(), "{err}");
    }

    #[test]
    fn a_peer_that_hangs_up_in_the_middle_of_its_answer_is_no_offender() {
        let err = NetworkDiscoveryError::from_stream_error(RpcError::ServerClosedRequest);
        assert!(offence_severity(&err).is_none(), "{err}");
    }

    #[test]
    fn a_relayed_claim_that_fails_validation_does_not_end_the_round() {
        // A peer behind NAT, or one we simply cannot use, is skipped for free.
        assert_eq!(
            classify_relay_failure(&validation_error(PeerValidatorError::PeerHasNoUsableAddresses {
                peer: NodeId::default()
            })),
            Some(false)
        );
        assert_eq!(
            classify_relay_failure(&validation_error(PeerValidatorError::PeerHasNoAddresses {
                peer: NodeId::default()
            })),
            Some(false)
        );

        // So is a claim over this node's limits, which a peer on another version may accept
        assert_eq!(
            classify_relay_failure(&validation_error(PeerValidatorError::InvalidMultiaddr(
                "bad address".to_string()
            ))),
            Some(false)
        );
        assert_eq!(
            classify_relay_failure(&NetworkDiscoveryError::PeerValidationError(
                DhtPeerValidatorError::IdentityTooManyClaims { length: 2, max: 1 }
            )),
            Some(false)
        );

        // A forged signature is skipped too, but counts against the sync peer.
        assert_eq!(
            classify_relay_failure(&validation_error(PeerValidatorError::InvalidPeerSignature {
                peer: NodeId::default()
            })),
            Some(true)
        );
    }

    /// Older nodes accept and relay any DNS name. A sync peer relaying many claims with names we do not use
    /// (wildcard sybils, say) is not hostile, and must not be banned for it.
    #[test]
    fn relayed_claims_with_unusual_dns_names_do_not_count_against_the_sync_peer() {
        use tari_comms::{
            multiaddr::Multiaddr,
            peer_manager::{NodeIdentity, PeerFeatures, PeerIdentityClaim},
        };

        use crate::{DhtConfig, peer_validator::PeerValidator, rpc::UnvalidatedPeerInfo};

        let config = DhtConfig::default_local_test();
        let validator = PeerValidator::new(&config);
        let mut hostile_claims = 0usize;
        for i in 0..10u8 {
            let unusual: Multiaddr = format!("/dns4/a_{i}.example.com/tcp/1").parse().unwrap();
            // Half come with a usable address too, half with only the unusual name
            let mut addresses = vec![unusual];
            if i % 2 == 0 {
                addresses.push(format!("/ip4/23.23.23.{i}/tcp/18189").parse().unwrap());
            }
            let node_identity = NodeIdentity::random_multiple_addresses(
                &mut rand::rng(),
                addresses.clone(),
                PeerFeatures::COMMUNICATION_NODE,
            );
            let relayed = UnvalidatedPeerInfo {
                public_key: node_identity.public_key().clone(),
                claims: vec![PeerIdentityClaim {
                    addresses,
                    features: PeerFeatures::COMMUNICATION_NODE,
                    signature: node_identity.identity_signature_read().clone().unwrap(),
                }],
            };
            match validator.validate_peer(relayed, None) {
                Ok(peer) => assert_eq!(peer.addresses.len(), 1),
                Err(err) => {
                    let err = NetworkDiscoveryError::from(err);
                    if classify_relay_failure(&err) == Some(true) {
                        hostile_claims = hostile_claims.saturating_add(1);
                    }
                },
            }
        }
        assert_eq!(hostile_claims, 0);
        assert!(hostile_claims <= MAX_HOSTILE_RELAYED_CLAIMS);
    }

    #[test]
    fn a_local_failure_ends_the_round() {
        // Nothing to do with what the sync peer sent, so the round cannot continue.
        assert_eq!(
            classify_relay_failure(&NetworkDiscoveryError::PeerManagerError(PeerManagerError::BannedPeer)),
            None
        );
        assert_eq!(classify_relay_failure(&NetworkDiscoveryError::NoSyncPeers), None);
    }

    /// Serves one row every four seconds, for ever. Each row is inside the per-row timeout.
    struct Drip;

    #[tari_comms::async_trait]
    impl DhtRpcService for Drip {
        async fn get_peers(&self, _: Request<GetPeersRequest>) -> Result<Streaming<GetPeersResponse>, RpcStatus> {
            let (tx, rx) = mpsc::channel(1);
            tokio::spawn(async move {
                loop {
                    time::sleep(Duration::from_secs(4)).await;
                    // A record that does not convert is skipped, so the rows cost the client nothing but time
                    let row = GetPeersResponse {
                        peer: Some(Default::default()),
                    };
                    if tx.send(Ok(row)).await.is_err() {
                        break;
                    }
                }
            });
            Ok(Streaming::new(rx))
        }
    }

    #[tokio::test(start_paused = true)]
    async fn story_27_2_a_discovery_round_leaves_a_peer_that_drips_its_rows() {
        let mut server = MockRpcServer::new(
            rpc::DhtService::new(Drip),
            build_node_identity(PeerFeatures::COMMUNICATION_NODE),
        );
        server.serve();
        let client_peer = build_node_identity(PeerFeatures::COMMUNICATION_NODE).to_peer();
        let conn = server
            .create_connection(client_peer, ProtocolId::from_static(rpc::DhtClient::PROTOCOL_NAME))
            .await;
        let (connectivity, connectivity_mock) = create_connectivity_mock();
        connectivity_mock.spawn();
        let (event_tx, _) = broadcast::channel(1);
        let context = NetworkDiscoveryContext {
            config: Arc::new(DhtConfig::default_local_test()),
            peer_manager: build_peer_manager(),
            connectivity,
            node_identity: build_node_identity(PeerFeatures::COMMUNICATION_NODE),
            num_rounds: Default::default(),
            all_attempted_peers: Default::default(),
            event_tx,
            last_round: Default::default(),
            bootstrap_method: Arc::new(RwLock::new(BootstrapMethod::None)),
            bootstrap_started_at: Arc::new(RwLock::new(None)),
        };
        let params = DiscoveryParams {
            peers: vec![],
            num_peers_to_request: 500,
        };
        let mut discovering = Discovering::new(params, context);

        let started = time::Instant::now();
        let result = discovering.request_from_peers(conn).await;

        assert!(
            matches!(result, Err(NetworkDiscoveryError::Timeout { ref operation, .. }) if operation == "discovering_sync"),
            "{result:?}"
        );
        assert!(started.elapsed() < PEER_SYNC_TIMEOUT + Duration::from_secs(5));
    }

    /// The `n` that marks the other user's request. Discovery asks for another number.
    const SYNC_ROWS: u32 = 7;

    /// Answers discovery at once with no rows. The other user's request is held until the test lets it go.
    struct HeldSync(Arc<tokio::sync::Semaphore>, Arc<tokio::sync::Notify>);

    #[tari_comms::async_trait]
    impl DhtRpcService for HeldSync {
        async fn get_peers(&self, request: Request<GetPeersRequest>) -> Result<Streaming<GetPeersResponse>, RpcStatus> {
            let (tx, rx) = mpsc::channel(1);
            if request.into_message().n == SYNC_ROWS {
                let release = self.0.clone();
                self.1.notify_one();
                tokio::spawn(async move {
                    let _permit = release.acquire().await;
                    let _result = tx.send(Ok(GetPeersResponse { peer: None })).await;
                });
            }
            Ok(Streaming::new(rx))
        }
    }

    #[tokio::test]
    async fn discovery_leaves_a_connection_that_a_sync_is_using_or_that_is_pinned_and_closes_an_idle_one() {
        let release = Arc::new(tokio::sync::Semaphore::new(0));
        let mut server = MockRpcServer::new(
            rpc::DhtService::new(HeldSync(release.clone(), Default::default())),
            build_node_identity(PeerFeatures::COMMUNICATION_NODE),
        );
        server.serve();
        let protocol = ProtocolId::from_static(rpc::DhtClient::PROTOCOL_NAME);
        let us = build_node_identity(PeerFeatures::COMMUNICATION_NODE).to_peer();
        let (conn, mut servers_end) = server.create_connection_pair(us, protocol).await;
        let (mut connectivity, connectivity_mock) = create_connectivity_mock();
        connectivity_mock.spawn();
        let (event_tx, _) = broadcast::channel(1);
        let context = NetworkDiscoveryContext {
            config: Arc::new(DhtConfig::default_local_test()),
            peer_manager: build_peer_manager(),
            connectivity: connectivity.clone(),
            node_identity: build_node_identity(PeerFeatures::COMMUNICATION_NODE),
            num_rounds: Default::default(),
            all_attempted_peers: Default::default(),
            event_tx,
            last_round: Default::default(),
            bootstrap_method: Arc::new(RwLock::new(BootstrapMethod::None)),
            bootstrap_started_at: Arc::new(RwLock::new(None)),
        };
        let params = DiscoveryParams {
            peers: vec![],
            num_peers_to_request: 500,
        };
        let mut discovering = Discovering::new(params, context);

        // The sync is in flight while the discovery round runs on the same connection
        let mut sync_client = conn.clone().connect_rpc::<rpc::DhtClient>().await.unwrap();
        let mut sync = sync_client
            .get_peers(GetPeersRequest {
                n: SYNC_ROWS,
                ..Default::default()
            })
            .await
            .unwrap();
        discovering.request_from_peers(conn.clone()).await.unwrap();
        assert!(
            conn.is_connected(),
            "discovery closed a connection that a sync was using"
        );
        // The peer being served sees it in use too, so its own discovery leaves it
        assert!(
            !servers_end
                .disconnect_if_idle(tari_comms::Minimized::Yes, "test")
                .await
                .unwrap()
        );
        release.add_permits(1);
        let row = time::timeout(Duration::from_secs(10), sync.next())
            .await
            .expect("the sync hung");
        assert!(matches!(row, Some(Ok(_))), "{row:?}");
        assert!(
            time::timeout(Duration::from_secs(10), sync.next())
                .await
                .unwrap()
                .is_none()
        );

        // An allow-listed (pinned) peer is left connected, idle or not
        connectivity
            .add_peer_to_allow_list(conn.peer_node_id().clone())
            .await
            .unwrap();
        discovering.request_from_peers(conn.clone()).await.unwrap();
        assert!(conn.is_connected(), "discovery closed a pinned peer");
        connectivity
            .remove_peer_from_allow_list(conn.peer_node_id().clone())
            .await
            .unwrap();

        // Once the sync is over, its idle session keeps nothing: the round closes the connection, as before
        discovering.request_from_peers(conn.clone()).await.unwrap();
        time::timeout(Duration::from_secs(10), conn.clone().on_disconnect())
            .await
            .expect("discovery left an idle connection open");
    }

    /// A sync is many requests. Between two of them the next one may be on its way, so the node that serves them does not
    /// close the connection at once, and does close it when nothing more comes.
    #[tokio::test]
    async fn a_served_connection_is_in_use_for_a_moment_after_a_session_opens_and_after_each_request() {
        let mut server = MockRpcServer::new(
            rpc::DhtService::new(HeldSync(Arc::new(tokio::sync::Semaphore::new(0)), Default::default())),
            build_node_identity(PeerFeatures::COMMUNICATION_NODE),
        );
        server.serve();
        let protocol = ProtocolId::from_static(rpc::DhtClient::PROTOCOL_NAME);
        let us = build_node_identity(PeerFeatures::COMMUNICATION_NODE).to_peer();
        let (conn, mut servers_end) = server.create_connection_pair(us, protocol).await;
        let mut close = async || {
            servers_end
                .disconnect_if_idle(tari_comms::Minimized::Yes, "test")
                .await
                .unwrap()
        };

        let mut client = conn.clone().connect_rpc::<rpc::DhtClient>().await.unwrap();
        assert!(!close().await, "closed before the first request could arrive");
        time::sleep(Duration::from_millis(1500)).await;

        let mut rows = client.get_peers(GetPeersRequest::default()).await.unwrap();
        assert!(rows.next().await.is_none());
        assert!(!close().await, "closed before the next request could arrive");
        assert!(conn.is_connected());

        time::sleep(Duration::from_millis(1500)).await;
        assert!(close().await, "a session that asks nothing more keeps the connection");
    }

    /// A peer that polls every 2 s makes its connection look used about half the time. Whoever wants to close it waits for a free moment.
    #[tokio::test]
    async fn a_connection_that_is_only_polled_is_closed_between_two_polls() {
        let mut server = MockRpcServer::new(
            rpc::DhtService::new(HeldSync(Arc::new(tokio::sync::Semaphore::new(0)), Default::default())),
            build_node_identity(PeerFeatures::COMMUNICATION_NODE),
        );
        server.serve();
        let protocol = ProtocolId::from_static(rpc::DhtClient::PROTOCOL_NAME);
        let us = build_node_identity(PeerFeatures::COMMUNICATION_NODE).to_peer();
        let (conn, mut servers_end) = server.create_connection_pair(us, protocol).await;
        let mut client = conn.clone().connect_rpc::<rpc::DhtClient>().await.unwrap();
        let polled = Arc::new(tokio::sync::Notify::new());
        let first_poll = polled.clone();
        let poller = tokio::spawn(async move {
            while let Ok(mut rows) = client.get_peers(GetPeersRequest::default()).await {
                while rows.next().await.is_some() {}
                polled.notify_one();
                time::sleep(Duration::from_secs(2)).await;
            }
        });
        first_poll.notified().await;
        assert!(
            !servers_end
                .disconnect_if_idle(tari_comms::Minimized::Yes, "test")
                .await
                .unwrap(),
            "the poll was not seen"
        );
        assert!(
            servers_end
                .disconnect_once_idle(tari_comms::Minimized::Yes, "test")
                .await
                .unwrap(),
            "a polled connection stays open"
        );
        poller.abort();
    }

    #[tokio::test]
    async fn a_peer_is_not_banned_when_this_node_closes_during_a_discovery_request() {
        let asked = Arc::new(tokio::sync::Notify::new());
        let mut server = MockRpcServer::new(
            rpc::DhtService::new(HeldSync(Arc::new(tokio::sync::Semaphore::new(0)), asked.clone())),
            build_node_identity(PeerFeatures::COMMUNICATION_NODE),
        );
        server.serve();
        let us = build_node_identity(PeerFeatures::COMMUNICATION_NODE).to_peer();
        let conn = server
            .create_connection(us, ProtocolId::from_static(rpc::DhtClient::PROTOCOL_NAME))
            .await;
        let (connectivity, connectivity_mock) = create_connectivity_mock();
        let connectivity_state = connectivity_mock.get_shared_state();
        connectivity_mock.spawn();
        let (event_tx, _) = broadcast::channel(1);
        let context = NetworkDiscoveryContext {
            config: Arc::new(DhtConfig::default_local_test()),
            peer_manager: build_peer_manager(),
            connectivity,
            node_identity: build_node_identity(PeerFeatures::COMMUNICATION_NODE),
            num_rounds: Default::default(),
            all_attempted_peers: Default::default(),
            event_tx,
            last_round: Default::default(),
            bootstrap_method: Arc::new(RwLock::new(BootstrapMethod::None)),
            bootstrap_started_at: Arc::new(RwLock::new(None)),
        };
        // the server holds a request for this many rows
        let params = DiscoveryParams {
            peers: vec![],
            num_peers_to_request: SYNC_ROWS,
        };
        let mut discovering = Discovering::new(params, context);
        let mut ours = conn.clone();
        let (result, ()) = tokio::join!(discovering.request_from_peers(conn.clone()), async {
            asked.notified().await;
            ours.disconnect(tari_comms::Minimized::No, "test").await.unwrap();
        });
        assert!(matches!(result, Err(NetworkDiscoveryError::RpcError(_))), "{result:?}");
        time::sleep(Duration::from_millis(200)).await;
        let banned = connectivity_state.take_banned_peers().await;
        assert!(banned.is_empty(), "{banned:?}");
    }
}

