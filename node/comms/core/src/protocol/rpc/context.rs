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

use std::{fmt, sync::Arc};

use async_trait::async_trait;

use super::RpcError;
use crate::{
    PeerConnection,
    PeerManager,
    RefKind,
    connection_manager::PoolAddressGroup,
    connectivity::{ConnectivityRequester, ConnectivitySelection},
    peer_manager::{NodeId, OrNotFound, Peer},
};

/// Abstraction of the comms backend calls provided to RPC services.
#[async_trait]
pub trait RpcCommsProvider: Send + Sync {
    async fn fetch_peer(&self, node_id: &NodeId) -> Result<Peer, RpcError>;
    async fn dial_peer(&mut self, node_id: &NodeId) -> Result<PeerConnection, RpcError>;
    async fn select_connections(&mut self, selection: ConnectivitySelection) -> Result<Vec<PeerConnection>, RpcError>;

    /// The live connection to `node_id`, if there is one (a weak handle). The RPC server reads it to learn which
    /// direction the connection was made in and its real remote address (Story 18.7). `None` when unknown: a
    /// provider that cannot say gets no address cap and no reserved share for its peers.
    async fn connection_for(&mut self, _node_id: &NodeId) -> Option<PeerConnection> {
        None
    }
}

/// Provides access to the `PeerManager` and connectivity manager.
#[derive(Clone, Debug)]
pub(crate) struct RpcCommsBackend {
    connectivity: ConnectivityRequester,
    peer_manager: Arc<PeerManager>,
}

impl RpcCommsBackend {
    pub(super) fn new(peer_manager: Arc<PeerManager>, connectivity: ConnectivityRequester) -> Self {
        Self {
            connectivity,
            peer_manager,
        }
    }

    pub fn peer_manager(&self) -> &PeerManager {
        &self.peer_manager
    }
}

#[async_trait]
impl RpcCommsProvider for RpcCommsBackend {
    async fn fetch_peer(&self, node_id: &NodeId) -> Result<Peer, RpcError> {
        self.peer_manager
            .find_by_node_id(node_id)
            .await
            .or_not_found(node_id)
            .map_err(Into::into)
    }

    async fn dial_peer(&mut self, node_id: &NodeId) -> Result<PeerConnection, RpcError> {
        // RPC backend dials on behalf of an arbitrary service handler. The handler decides if
        // it needs to pin the connection beyond the call by cloning Strong from this Weak
        // handle.
        self.connectivity
            .dial_peer(node_id.clone(), RefKind::Weak)
            .await
            .map_err(Into::into)
    }

    async fn select_connections(&mut self, selection: ConnectivitySelection) -> Result<Vec<PeerConnection>, RpcError> {
        self.connectivity
            .select_connections(selection)
            .await
            .map_err(Into::into)
    }

    async fn connection_for(&mut self, node_id: &NodeId) -> Option<PeerConnection> {
        self.connectivity
            .get_connection(node_id.clone(), RefKind::Weak)
            .await
            .ok()
            .flatten()
    }
}

/// Story 20.12a: what the server read from the connection a session runs on, never from anything the peer says. It is read whether or not
/// the session policies are configured. When the connection could not be looked up it is not dialled, and its range is the one such peers share
/// (`0.0.0.0`).
#[derive(Debug, Clone, Copy, Default, PartialEq, Eq)]
pub struct SessionOrigin {
    /// This node dialled the connection (it is outbound).
    pub dialled: bool,
    /// The address range of the remote end (Story 18.9's `pool_address_group`: an IPv4 /16, an IPv6 /32). `None` for loopback, an exempt
    /// source and an address with no range.
    pub range: Option<PoolAddressGroup>,
}

pub struct RequestContext {
    request_id: u32,
    #[allow(dead_code)]
    backend: Box<dyn RpcCommsProvider>,
    node_id: NodeId,
    /// Story 18.8: the per-source bucket (an IPv4 address or an IPv6 /64: Story 18.7's `per_source_key`) of the session's inbound stranger,
    /// read from the connection by the server and never from anything the peer says. `None` for a priority peer, a loopback or exempt
    /// source. Peers whose connection the server could not look up share one bucket (`0.0.0.0`).
    source: Option<std::net::IpAddr>,
    /// Story 20.12a: see [SessionOrigin]
    origin: SessionOrigin,
    /// Story 20.12b: the server counts this session's peer as one it chose: dialled and (where the node says what that is, Story 20.15b)
    /// answered, or proven within the per-range limit (Story 20.5). With both session policies off, only the dialled half is read.
    priority: bool,
}

impl RequestContext {
    pub(super) fn new(request_id: u32, node_id: NodeId, backend: Box<dyn RpcCommsProvider>) -> Self {
        Self {
            request_id,
            backend,
            node_id,
            source: None,
            origin: SessionOrigin::default(),
            priority: false,
        }
    }

    /// Story 18.8: sets the per-source bucket the server read for this session.
    pub(super) fn with_source(mut self, source: Option<std::net::IpAddr>) -> Self {
        self.source = source;
        self
    }

    /// Story 18.8: the per-source bucket of this request's session (see the field); services that cap a resource per source read it.
    pub fn source_bucket(&self) -> Option<std::net::IpAddr> {
        self.source
    }

    /// Story 20.12a: sets what the server read from this session's connection.
    pub(super) fn with_origin(mut self, origin: SessionOrigin) -> Self {
        self.origin = origin;
        self
    }

    /// Story 20.12a: whether this node dialled the session's connection, and its address range.
    pub fn session_origin(&self) -> SessionOrigin {
        self.origin
    }

    /// Story 20.12b: sets whether the server counts this session's peer as one it chose.
    pub(super) fn with_priority(mut self, priority: bool) -> Self {
        self.priority = priority;
        self
    }

    /// Story 20.12b: whether the server counts this session's peer as one it chose, as read when the session was opened (see the field).
    pub fn session_priority(&self) -> bool {
        self.priority
    }

    pub fn peer_node_id(&self) -> &NodeId {
        &self.node_id
    }

    pub fn request_id(&self) -> u32 {
        self.request_id
    }

    #[allow(dead_code)]
    pub async fn fetch_peer(&self) -> Result<Peer, RpcError> {
        self.backend.fetch_peer(&self.node_id).await
    }

    #[allow(dead_code)]
    async fn dial_peer(&mut self, node_id: &NodeId) -> Result<PeerConnection, RpcError> {
        self.backend.dial_peer(node_id).await
    }

    #[allow(dead_code)]
    async fn select_connections(&mut self, selection: ConnectivitySelection) -> Result<Vec<PeerConnection>, RpcError> {
        self.backend.select_connections(selection).await
    }
}

impl fmt::Debug for RequestContext {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        f.debug_struct("RequestContext")
            .field("node_id", &self.node_id)
            .field("backend", &"dyn RpcCommsProvider")
            .finish()
    }
}
