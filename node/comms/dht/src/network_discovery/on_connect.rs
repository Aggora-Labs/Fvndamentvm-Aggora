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

use std::{convert::TryInto, time::Duration};

use futures::{Stream, StreamExt};
use log::*;
use tari_comms::{
    PeerConnection,
    PeerManager,
    connectivity::ConnectivityEvent,
    peer_manager::{NodeId, peer_source_key},
    protocol::rpc::RpcError,
};
use tokio::{sync::broadcast, time};

use crate::{
    DhtConfig,
    event::DhtEvent,
    network_discovery::{
        DhtNetworkDiscoveryRoundInfo,
        NetworkDiscoveryError,
        state_machine::{DiscoveryPhase, NetworkDiscoveryContext, StateEvent, remember_bounded},
    },
    peer_validator::PeerValidator,
    proto::rpc::{GetPeersRequest, GetPeersResponse},
    rpc,
    rpc::UnvalidatedPeerInfo,
};
const LOG_TARGET: &str = "comms::dht::network_discovery:onconnect";
/// Story 20.17 (D-834, AGC-09 N-6, E11): the most rows this node asks of a peer it has just connected to, and the most it
/// takes from the reply, whatever the peer sends. A node with an empty table that is reached first by a stranger would
/// otherwise take 100 rows, its whole table, from that one source.
///
/// Derivation: twice the default pool (`num_neighbouring_nodes` + `num_random_nodes` = 12), so one honest peer alone
/// still gives the node more candidates than it has pool slots, even when half of what it names is out of reach or in a
/// range the pool cap (3 a /16) refuses. More is learned from every peer the node connects to next, each under its own
/// source's quota (`MAX_UNREACHED_PEERS_PER_SOURCE`, 100), and from the discovery rounds. `[ESTIMATE]`.
pub const FIRST_CONTACT_PEER_ROWS: u32 = 24;
/// The most peers remembered as already synced from; the one remembered longest is forgotten first. Derivation: twice
/// the listener's default limit of 500 inbound connections, so every peer connected at one time is remembered. A
/// forgotten peer is only asked again when it next connects, and what it sends is bound by its source's quota.
pub(super) const MAX_PREV_SYNCED_PEERS: usize = 1_000;
/// The longest one first-contact sync may take, however its peer paces the reply (upstream Tari #8266). Peers are synced
/// from one at a time, so a peer that drips its rows would hold up every one that connects after it.
const FIRST_CONTACT_SYNC_TIMEOUT: Duration = Duration::from_secs(30);

#[derive(Debug)]
pub(super) struct OnConnect {
    context: NetworkDiscoveryContext,
    pub(super) prev_synced: Vec<NodeId>,
}

impl OnConnect {
    pub fn new(context: NetworkDiscoveryContext) -> Self {
        Self {
            context,
            prev_synced: Vec::new(),
        }
    }

    pub async fn next_event(&mut self) -> StateEvent {
        let mut connectivity_events = self.context.connectivity.get_event_subscription();
        loop {
            let event = connectivity_events.recv().await;
            match event {
                Ok(ConnectivityEvent::PeerConnected(conn)) => {
                    if conn.peer_features().is_client() {
                        continue;
                    }
                    if self.prev_synced.contains(conn.peer_node_id()) {
                        debug!(
                            target: LOG_TARGET,
                            "Already synced from peer `{}`. Skipping",
                            conn.peer_node_id()
                        );
                        continue;
                    }

                    debug!(
                        target: LOG_TARGET,
                        "Node peer `{}` connected. Syncing peers...",
                        conn.peer_node_id()
                    );

                    match self.sync_peers(*conn.clone()).await {
                        Ok(_) => continue,
                        Err(err @ NetworkDiscoveryError::PeerValidationError(_)) => {
                            warn!(target: LOG_TARGET, "{err}. Banning peer.");
                            if let Err(err) = self
                                .context
                                .connectivity
                                .ban_peer_until(
                                    conn.peer_node_id().clone(),
                                    self.config().ban_duration,
                                    err.to_string(),
                                )
                                .await
                            {
                                return err.into();
                            }
                        },
                        Err(err) => debug!(
                            target: LOG_TARGET,
                            "Failed to peer sync from `{}`: {}",
                            conn.peer_node_id(),
                            err
                        ),
                    }

                    self.remember_synced(conn.peer_node_id().clone());
                },
                Ok(_) => { /* Nothing to do */ },
                Err(broadcast::error::RecvError::Lagged(n)) => {
                    warn!(target: LOG_TARGET, "Lagged behind on {n} connectivity event(s)")
                },
                Err(broadcast::error::RecvError::Closed) => {
                    break;
                },
            }
        }

        StateEvent::Shutdown
    }

    pub(super) fn remember_synced(&mut self, node_id: NodeId) {
        remember_bounded(&mut self.prev_synced, [node_id], MAX_PREV_SYNCED_PEERS);
    }

    async fn sync_peers(&mut self, mut conn: PeerConnection) -> Result<(), NetworkDiscoveryError> {
        let source = peer_source_key(conn.address(), conn.peer_node_id());
        let deadline = time::Instant::now()
            .checked_add(FIRST_CONTACT_SYNC_TIMEOUT)
            .unwrap_or_else(time::Instant::now);
        let timed_out = |peer: &NodeId| NetworkDiscoveryError::Timeout {
            operation: "on_connect_sync".to_string(),
            peer: peer.to_string(),
            duration: format!("{FIRST_CONTACT_SYNC_TIMEOUT:.0?}"),
        };
        let sync_peer = conn.peer_node_id().clone();
        let mut client = time::timeout_at(deadline, conn.connect_rpc::<rpc::DhtClient>())
            .await
            .map_err(|_| timed_out(&sync_peer))??;
        let request = client.get_peers(GetPeersRequest {
                n: FIRST_CONTACT_PEER_ROWS,
                include_clients: false,
                max_claims: self.config().max_permitted_peer_claims.try_into().unwrap_or_else(|_| {
                    error!(target: LOG_TARGET, "Node configured to accept more than u32::MAX claims per peer");
                    u32::MAX
                }),
                max_addresses_per_claim: self
                    .config()
                    .peer_validator_config
                    .max_permitted_peer_addresses_per_claim
                    .try_into()
                    .unwrap_or_else(|_| {
                        error!(target: LOG_TARGET, "Node configured to accept more than u32::MAX addresses per claim");
                        u32::MAX
                    }),
            });
        let peer_stream = time::timeout_at(deadline, request)
            .await
            .map_err(|_| timed_out(&sync_peer))??;

        let num_added = absorb_first_contact_rows(
            &self.context.peer_manager,
            self.config(),
            &source,
            &sync_peer,
            until(Box::pin(peer_stream), deadline),
        )
        .await;

        debug!(
            target: LOG_TARGET,
            "Added {num_added} peer(s) from peer `{sync_peer}`"
        );
        if num_added > 0 {
            self.context
                .publish_event(DhtEvent::NetworkDiscoveryPeersAdded(DhtNetworkDiscoveryRoundInfo {
                    num_new_peers: num_added,
                    num_duplicate_peers: 0,
                    num_succeeded: num_added,
                    sync_peers: vec![sync_peer.clone()],
                    phase: DiscoveryPhase::General, // This is regular peer connection, not seed bootstrap
                }));
        }

        Ok(())
    }

    /// Returns true if the peer is a new peer
    #[cfg(test)]
    pub(super) async fn validate_and_add_peer(
        &self,
        peer: UnvalidatedPeerInfo,
        source: &str,
    ) -> Result<bool, NetworkDiscoveryError> {
        validate_and_add_peer(&self.context.peer_manager, self.config(), peer, source).await
    }

    #[inline]
    fn config(&self) -> &DhtConfig {
        &self.context.config
    }
}

/// Returns true if the peer is a new peer
async fn validate_and_add_peer(
    peer_manager: &PeerManager,
    config: &DhtConfig,
    peer: UnvalidatedPeerInfo,
    source: &str,
) -> Result<bool, NetworkDiscoveryError> {
    let peer_validator = PeerValidator::new(config);
    let maybe_existing_peer = peer_manager.find_by_public_key(&peer.public_key).await?;
    let is_new_peer = maybe_existing_peer.is_none();
    let valid_peer = peer_validator.validate_peer(peer, maybe_existing_peer)?;
    peer_manager
        .add_or_update_peer_from_source(valid_peer, source.to_string())
        .await?;
    Ok(is_new_peer)
}

/// Story 20.17: takes rows from the `get_peers` reply of a peer this node has just connected to, at most
/// [`FIRST_CONTACT_PEER_ROWS`] of them whatever it sends (the stream is closed after that many), each stored under
/// `source`'s quota. Returns how many were new peers.
pub(crate) async fn absorb_first_contact_rows<S>(
    peer_manager: &PeerManager,
    config: &DhtConfig,
    source: &str,
    sync_peer: &NodeId,
    peer_stream: S,
) -> usize
where
    S: Stream<Item = Result<GetPeersResponse, RpcError>> + Unpin,
{
    // Take up to `FIRST_CONTACT_PEER_ROWS`, then close the stream.
    let mut peer_stream = peer_stream.take(FIRST_CONTACT_PEER_ROWS as usize);
    let mut num_added = 0usize;
    while let Some(resp) = peer_stream.next().await {
        match resp {
            Ok(resp) => match resp.peer.and_then(|peer| UnvalidatedPeerInfo::try_from(peer).ok()) {
                Some(peer) => {
                    let pub_key = peer.public_key.clone();
                    match validate_and_add_peer(peer_manager, config, peer, source).await {
                        Ok(new_peer) => {
                            if new_peer {
                                debug!(target: LOG_TARGET, "Added new peer `{pub_key}` from `{sync_peer}`");
                                num_added = num_added.saturating_add(1);
                            }
                        },
                        Err(e) => {
                            debug!(target: LOG_TARGET, "Failed to validate peer `{pub_key}` from `{sync_peer}`: {e}");
                        },
                    }
                },
                None => {
                    debug!(target: LOG_TARGET, "Invalid response from peer `{sync_peer}`");
                },
            },
            Err(err) => {
                debug!(target: LOG_TARGET, "Error response from peer `{sync_peer}`: {err}");
            },
        }
    }
    num_added
}

/// Ends `peer_stream` at `deadline`, whether or not it has more to give.
fn until<S>(peer_stream: S, deadline: time::Instant) -> impl Stream<Item = S::Item> + Unpin
where S: Stream + Unpin {
    peer_stream.take_until(Box::pin(time::sleep_until(deadline)))
}

#[cfg(test)]
mod test {
    use futures::stream;

    use super::*;

    #[tokio::test]
    async fn story_20_29_a_first_contact_reply_that_never_ends_is_left_at_the_deadline() {
        let reply = stream::iter([1u8]).chain(stream::pending());
        let deadline = time::Instant::now() + Duration::from_millis(100);
        let rows = time::timeout(Duration::from_secs(30), until(reply, deadline).collect::<Vec<_>>())
            .await
            .expect("the reply was not left at its deadline");
        assert_eq!(rows, vec![1u8]);
    }
}
