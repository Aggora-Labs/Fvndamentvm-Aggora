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

use std::{
    cmp,
    collections::HashMap,
    convert::TryInto,
    sync::{Arc, Mutex},
    time::Duration,
};

use log::*;
use tari_comms::{
    PeerManager,
    peer_manager::{NodeId, Peer, PeerFeatures},
    protocol::rpc::{Request, RpcError, RpcStatus, Streaming},
    utils,
};
use tokio::{sync::mpsc, task, time::Instant};

use crate::{
    DhtConfig,
    proto::rpc::{GetPeersRequest, GetPeersResponse},
    rpc::{DhtRpcService, UnvalidatedPeerInfo},
};
const LOG_TARGET: &str = "comms::dht::rpc";

/// Story 20.17 (D-834, AGC-09 N-6): how long one peer's `get_peers` calls are counted together.
pub const GET_PEERS_WINDOW: Duration = Duration::from_secs(60);
/// Story 20.17: the most `get_peers` calls one peer (one node id) may make in [`GET_PEERS_WINDOW`]; the next is refused
/// until the window is over. Derivation: an honest node asks a peer once when it connects and once in each discovery round
/// it picks that peer for (a round picks five peers, a peer is not picked again within a cycle), so one or two calls a
/// minute; 4 leaves two doublings of room and holds one identity to 4 x `max_peers_to_sync_per_round` (500) = 2,000 rows
/// a minute, where the reply of one call alone was unbounded in count. Many identities from one address are held by the
/// RPC session limits (`rpc_max_sessions_per_address`), not by this budget. `[ESTIMATE]`.
pub const GET_PEERS_CALLS_PER_WINDOW: u32 = 4;
/// Story 20.17: the most peers whose budget is tracked at once, twice the listener's default limit of 500 inbound
/// connections. When it is reached the spent windows are dropped, and if all are still running the one that started
/// first is dropped, so the table never grows past it however many identities call.
pub const GET_PEERS_MAX_TRACKED_PEERS: usize = 1_000;

/// The `get_peers` calls each peer has made in its current window: `(window start, calls)`.
#[derive(Default)]
struct GetPeersBudget {
    peers: HashMap<NodeId, (Instant, u32)>,
}

impl GetPeersBudget {
    /// Counts a call by `peer` at `now`; false if it is over the budget and must be refused.
    fn allow(&mut self, peer: &NodeId, now: Instant) -> bool {
        if let Some((start, calls)) = self.peers.get_mut(peer) {
            if now.saturating_duration_since(*start) >= GET_PEERS_WINDOW {
                *start = now;
                *calls = 1;
                return true;
            }
            if *calls >= GET_PEERS_CALLS_PER_WINDOW {
                return false;
            }
            *calls = calls.saturating_add(1);
            return true;
        }
        if self.peers.len() >= GET_PEERS_MAX_TRACKED_PEERS {
            self.peers
                .retain(|_, (start, _)| now.saturating_duration_since(*start) < GET_PEERS_WINDOW);
        }
        if self.peers.len() >= GET_PEERS_MAX_TRACKED_PEERS {
            if let Some(oldest) = self.peers.iter().min_by_key(|(_, (start, _))| *start).map(|(id, _)| id.clone()) {
                self.peers.remove(&oldest);
            }
        }
        self.peers.insert(peer.clone(), (now, 1));
        true
    }
}

pub struct DhtRpcServiceImpl {
    peer_manager: Arc<PeerManager>,
    config: Arc<DhtConfig>,
    budget: Mutex<GetPeersBudget>,
}

impl DhtRpcServiceImpl {
    pub fn new(peer_manager: Arc<PeerManager>, config: Arc<DhtConfig>) -> Self {
        Self {
            peer_manager,
            config,
            budget: Mutex::new(GetPeersBudget::default()),
        }
    }

    /// Charges one `get_peers` call to `peer` against its budget (see [`GET_PEERS_CALLS_PER_WINDOW`])
    fn charge(&self, peer: &NodeId) -> bool {
        match self.budget.lock() {
            Ok(mut budget) => budget.allow(peer, Instant::now()),
            // A poisoned lock means another call panicked while counting; the count is only a rate limit
            Err(poisoned) => poisoned.into_inner().allow(peer, Instant::now()),
        }
    }

    pub fn stream_peers(
        &self,
        peers: Vec<Peer>,
        max_claims: usize,
        max_addresses_per_claim: usize,
    ) -> Streaming<GetPeersResponse> {
        if peers.is_empty() {
            return Streaming::empty();
        }

        // A maximum buffer size of 10 is selected arbitrarily and is to allow the producer/consumer some room to
        // buffer.
        let (tx, rx) = mpsc::channel(cmp::min(10, peers.len()));
        task::spawn(async move {
            let iter = peers
                .into_iter()
                .filter_map(|peer| {
                    let peer_info =
                        UnvalidatedPeerInfo::from_peer_limited_claims(peer, max_claims, max_addresses_per_claim);

                    if peer_info.claims.is_empty() {
                        None
                    } else {
                        Some(GetPeersResponse {
                            peer: Some(peer_info.into()),
                        })
                    }
                })
                .map(Ok);

            let _result = utils::mpsc::send_all(&tx, iter).await;
        });

        Streaming::new(rx)
    }
}

#[tari_comms::async_trait]
impl DhtRpcService for DhtRpcServiceImpl {
    async fn get_peers(&self, request: Request<GetPeersRequest>) -> Result<Streaming<GetPeersResponse>, RpcStatus> {
        let message = request.message();
        if !self.charge(request.context().peer_node_id()) {
            debug!(
                target: LOG_TARGET,
                "[get_peers] Refusing peer `{}`: over {GET_PEERS_CALLS_PER_WINDOW} calls in {GET_PEERS_WINDOW:?}",
                request.context().peer_node_id().short_str()
            );
            return Err(RpcStatus::general("get_peers budget spent, try again later"));
        }
        let excluded_peers = vec![request.context().peer_node_id().clone()];
        // Only nodes, whatever `include_clients` says: a wallet is not dialled by anyone, and naming it to a stranger
        // only says it exists (upstream Tari #8322). The field stays in the protocol and is ignored.
        let features = Some(PeerFeatures::COMMUNICATION_NODE);

        let max_claims = message.max_claims.try_into().map_err(|_|
            // This can't happen on a >= 32-bit arch
            RpcStatus::bad_request("max_claims is too large"))?;
        if max_claims == 0 {
            return Err(RpcStatus::bad_request("max_claims must be greater than zero"));
        }
        let max_addresses_per_claim = message.max_addresses_per_claim.try_into().map_err(|_|
            // This can't happen on a >= 32-bit arch
            RpcStatus::bad_request("max_addresses_per_claim is too large"))?;

        if max_addresses_per_claim == 0 {
            return Err(RpcStatus::bad_request(
                "max_addresses_per_claim must be greater than zero",
            ));
        }

        let external_addresses_only = !self.config.peer_validator_config.allow_test_addresses;
        // Serve up to as many peers as our peers are configured to request in a round, rather than a hard-coded
        // ceiling. This keeps the number of peers we send aligned with the number requested.
        let max_n = self.config.network_discovery.max_peers_to_sync_per_round as usize;
        let peers = self
            .peer_manager
            .discovery_syncing(
                message.n as usize,
                &excluded_peers,
                features,
                external_addresses_only,
                max_n,
            )
            .await
            .map_err(RpcError::from)?;

        let node_id = request.context().peer_node_id();
        debug!(
            target: LOG_TARGET,
            "[get_peers] Returning {}/{} peer(s) to peer `{}`",
            peers.len(),
            Some(message.n)
                .filter(|n| *n > 0)
                .as_ref()
                .map(ToString::to_string)
                .unwrap_or_else(|| "∞".into()),
            node_id.short_str()
        );

        Ok(self.stream_peers(peers, max_claims, max_addresses_per_claim))
    }
}

#[cfg(test)]
mod test {
    use super::*;

    fn id(n: u8) -> NodeId {
        NodeId::try_from(&[n; NodeId::byte_size()][..]).unwrap()
    }

    /// Story 20.17: a window allows its calls and refuses the next, then opens again once it is over
    #[test]
    fn story_20_17_the_get_peers_window_spends_down_and_reopens() {
        let mut budget = GetPeersBudget::default();
        let start = Instant::now();
        for _ in 0..GET_PEERS_CALLS_PER_WINDOW {
            assert!(budget.allow(&id(1), start));
        }
        assert!(!budget.allow(&id(1), start + GET_PEERS_WINDOW / 2));
        assert!(!budget.allow(&id(1), start + GET_PEERS_WINDOW - Duration::from_secs(1)));
        assert!(budget.allow(&id(1), start + GET_PEERS_WINDOW));
    }

    /// Story 20.17: however many identities call, the table never passes its bound, and a caller that has spent its
    /// window is not given a fresh one by being evicted while the table is not full
    #[test]
    fn story_20_17_the_get_peers_budget_table_is_bounded() {
        let mut budget = GetPeersBudget::default();
        let start = Instant::now();
        for n in 0..GET_PEERS_MAX_TRACKED_PEERS + 500 {
            let mut bytes = [0u8; NodeId::byte_size()];
            bytes[..8].copy_from_slice(&(n as u64).to_le_bytes());
            let peer = NodeId::try_from(&bytes[..]).unwrap();
            assert!(budget.allow(&peer, start + Duration::from_millis(n as u64)));
            assert!(budget.peers.len() <= GET_PEERS_MAX_TRACKED_PEERS);
        }
    }
}
