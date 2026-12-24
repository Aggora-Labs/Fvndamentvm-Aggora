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
/// relay's flood count. If it is the first sighting it is counted against its signer instead (so a signer that floods
/// is banned itself); a repeat is counted against nobody, because a signature does not make a message fresh and a
/// replay of one honest signed message must not be a way to ban its signer. Every relayed message, repeat or not, goes
/// into the relay's separate relayed count, which has a wider limit (see
/// `DhtConnectivity::check_and_ban_flooding_peers`): an honest relay is not banned for what it passed on, and a peer
/// that passes on a flood of messages signed by fresh identities is still bounded. An unsigned message, and one a peer
/// signed and delivered itself, stay with the delivering peer.
#[derive(Clone)]
pub struct RelayedMetrics<S> {
    next_service: S,
    metric_collector: MetricsCollectorHandle,
    forwarding: bool,
    propagate_joins: bool,
}

impl<S> RelayedMetrics<S> {
    pub fn new(service: S, metric_collector: MetricsCollectorHandle) -> Self {
        Self {
            next_service: service,
            metric_collector,
            forwarding: false,
            propagate_joins: false,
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
        // A node that carries nothing on has no relays to be fair to: a message somebody else signed is then the
        // delivering peer's own, unless it is a copy
        let may_be_passed_on = self.forwarding || self.propagate_joins || message.is_duplicate();
        if let Some(origin) = message
            .authenticated_origin
            .as_ref()
            .filter(|o| may_be_passed_on && **o != message.source_peer.public_key)
        {
            let signer = (!message.is_duplicate()).then(|| NodeId::from_public_key(origin));
            let _queued = self
                .metric_collector
                .write_metric_message_relayed(message.source_peer.node_id.clone(), signer);
        } else if self.forwarding && is_forwarded_ciphertext(&message) {
            let _queued = self
                .metric_collector
                .write_metric_message_relayed(message.source_peer.node_id.clone(), None);
        } else {
            // The delivering peer's own: it stays in that peer's count
        }
        self.next_service.call(message)
    }
}

/// True for a message this node cannot read, of a kind that nodes forward for each other, and not addressed to the peer
/// that delivered it. Its sender cannot be known, so it is taken as passed on: counted against the delivering peer's
/// wider limit, not the limit on its own messages, or an honest relay would be banned for forwarding (upstream Tari
/// #8322). Only asked when this node forwards (`enable_forwarding`, off in AGC): a node that forwards nothing has no
/// relays to be fair to, and counts such a message as the delivering peer's own.
fn is_forwarded_ciphertext(message: &DecryptedDhtMessage) -> bool {
    message.decryption_failed() &&
        message.dht_header.message_type.is_forwardable() &&
        message.dht_header.destination != message.source_peer.public_key
}

pub struct RelayedMetricsLayer {
    metric_collector: MetricsCollectorHandle,
    forwarding: bool,
    propagate_joins: bool,
}

impl RelayedMetricsLayer {
    pub fn new(metric_collector: MetricsCollectorHandle) -> Self {
        Self {
            metric_collector,
            forwarding: false,
            propagate_joins: false,
        }
    }

    /// Says what this node carries on for others: messages it forwards, and Joins it propagates.
    pub(crate) fn with_relaying(mut self, forwarding: bool, propagate_joins: bool) -> Self {
        self.forwarding = forwarding;
        self.propagate_joins = propagate_joins;
        self
    }
}

impl<S> Layer<S> for RelayedMetricsLayer {
    type Service = RelayedMetrics<S>;

    fn layer(&self, service: S) -> Self::Service {
        let mut middleware = RelayedMetrics::new(service, self.metric_collector.clone());
        middleware.forwarding = self.forwarding;
        middleware.propagate_joins = self.propagate_joins;
        middleware
    }
}

#[cfg(test)]
mod test {
    use std::time::Duration;

    use tari_comms::pipeline::PipelineError;

    use super::*;
    use crate::{
        connectivity::MetricsCollector,
        envelope::DhtMessageFlags,
        proto::envelope::DhtMessageType,
        test_utils::{make_dht_inbound_message, make_node_identity, service_spy},
    };

    /// An honest relay forwards ciphertext it cannot read. Counted as its own, that gets it banned by its neighbours.
    #[tokio::test]
    async fn story_20_29_forwarded_ciphertext_counts_against_the_passed_on_limit() {
        let mut collector = MetricsCollector::spawn(100, Duration::from_secs(60));
        let source = make_node_identity();
        let node_id = source.node_id().clone();
        let spy = service_spy();
        let mut service = RelayedMetricsLayer::new(collector.clone())
            .with_relaying(true, false)
            .layer(spy.to_service::<PipelineError>());
        assert!(collector.write_metric_message_received(node_id.clone()));
        let mut inbound = make_dht_inbound_message(&source, &vec![], DhtMessageFlags::ENCRYPTED, false, false).unwrap();
        inbound.dht_header.message_type = DhtMessageType::None;
        service.call(DecryptedDhtMessage::failed(inbound)).await.unwrap();

        let own = collector
            .get_messages_received_timeseries(node_id.clone())
            .await
            .unwrap();
        assert_eq!(own.count(), 0);
        assert_eq!(collector.get_relayed_exceeding(0).await.unwrap(), vec![node_id]);
    }
}
