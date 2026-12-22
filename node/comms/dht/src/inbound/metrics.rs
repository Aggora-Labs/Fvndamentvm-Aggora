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

use std::task::Poll;

use futures::task::Context;
use log::*;
use tari_comms::{message::InboundMessage, peer_manager::NodeId};
use tower::{Service, layer::Layer};

use crate::{connectivity::MetricsCollectorHandle, inbound::DecryptedDhtMessage};

const LOG_TARGET: &str = "comms::dht::metrics";

#[derive(Clone)]
pub struct Metrics<S> {
    next_service: S,
    metric_collector: MetricsCollectorHandle,
}

impl<S> Metrics<S> {
    pub fn new(service: S, metric_collector: MetricsCollectorHandle) -> Self {
        Self {
            next_service: service,
            metric_collector,
        }
    }
}

impl<S> Service<InboundMessage> for Metrics<S>
where S: Service<InboundMessage> + Clone + 'static
{
    type Error = S::Error;
    type Future = S::Future;
    type Response = S::Response;

    fn poll_ready(&mut self, cx: &mut Context<'_>) -> Poll<Result<(), Self::Error>> {
        self.next_service.poll_ready(cx)
    }

    fn call(&mut self, message: InboundMessage) -> Self::Future {
        if !self
            .metric_collector
            .write_metric_message_received(message.source_peer.clone())
        {
            debug!(target: LOG_TARGET, "Unable to write metric");
        }

        self.next_service.call(message)
    }
}

pub struct MetricsLayer {
    metric_collector: MetricsCollectorHandle,
}

impl MetricsLayer {
    pub fn new(metric_collector: MetricsCollectorHandle) -> Self {
        Self { metric_collector }
    }
}

impl<S> Layer<S> for MetricsLayer {
    type Service = Metrics<S>;

    fn layer(&self, service: S) -> Self::Service {
        Metrics::new(service, self.metric_collector.clone())
    }
}

/// Story 20.17 (D-834, AGC-09 E12): flood counting is by who SENT a message, not by who passed it on.
///
/// [`Metrics`] counts every message against the peer that delivered it, before anything is decoded, so junk is counted
/// too. This layer sits after the decryption and de-duplication layers, where the signature has been checked and a
/// repeat is known: a message signed by somebody other than the peer that delivered it was relayed, and it leaves the
/// relay's flood count. If it is the first sighting it is counted against its signer instead (so a signer that floods is
/// banned itself); a repeat is counted against nobody, because a signature does not make a message fresh and a replay of
/// one honest signed message must not be a way to ban its signer. Every relayed message, repeat or not, goes into the
/// relay's separate relayed count, which has a wider limit (see `DhtConnectivity::check_and_ban_flooding_peers`): an
/// honest relay is not banned for what it passed on, and a peer that passes on a flood of messages signed by fresh
/// identities is still bounded. An unsigned message, and one a peer signed and delivered itself, stay with the delivering
/// peer.
#[derive(Clone)]
pub struct RelayedMetrics<S> {
    next_service: S,
    metric_collector: MetricsCollectorHandle,
}

impl<S> RelayedMetrics<S> {
    pub fn new(service: S, metric_collector: MetricsCollectorHandle) -> Self {
        Self {
            next_service: service,
            metric_collector,
        }
    }
}

impl<S> Service<DecryptedDhtMessage> for RelayedMetrics<S>
where S: Service<DecryptedDhtMessage>
{
    type Error = S::Error;
    type Future = S::Future;
    type Response = S::Response;

    fn poll_ready(&mut self, cx: &mut Context<'_>) -> Poll<Result<(), Self::Error>> {
        self.next_service.poll_ready(cx)
    }

    fn call(&mut self, message: DecryptedDhtMessage) -> Self::Future {
        if let Some(origin) = message.authenticated_origin.as_ref().filter(|o| **o != message.source_peer.public_key) {
            let signer = (!message.is_duplicate()).then(|| NodeId::from_public_key(origin));
            let _queued = self
                .metric_collector
                .write_metric_message_relayed(message.source_peer.node_id.clone(), signer);
        }
        self.next_service.call(message)
    }
}

pub struct RelayedMetricsLayer {
    metric_collector: MetricsCollectorHandle,
}

impl RelayedMetricsLayer {
    pub fn new(metric_collector: MetricsCollectorHandle) -> Self {
        Self { metric_collector }
    }
}

impl<S> Layer<S> for RelayedMetricsLayer {
    type Service = RelayedMetrics<S>;

    fn layer(&self, service: S) -> Self::Service {
        RelayedMetrics::new(service, self.metric_collector.clone())
    }
}
