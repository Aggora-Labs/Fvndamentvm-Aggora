// Copyright 2019. The Tari Project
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
use std::ops::Deref;

use futures::FutureExt;
use log::*;
use tari_comms_dht::event::DhtEvent;
use tokio::{sync::broadcast, time::sleep};

use crate::base_node::state_machine_service::{
    BaseNodeStateMachine,
    states::{StateEvent, listening::Listening},
};

const LOG_TARGET: &str = "c::bn::state_machine_service::states::starting_state";

// The data structure handling Base Node Startup
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Starting;

impl Starting {
    /// Wait for the DHT to bootstrap, for at most `shared.bootstrap_timeout`, then report `Initialized`. A lone or first node has
    /// nobody to bootstrap from and relies on the timeout (`docs/operations/private-testnet.md` section 7): without it a ten-node `up.sh`
    /// never reaches `State: Listening`.
    pub async fn next_event(&mut self, shared: &mut BaseNodeStateMachine) -> StateEvent {
        info!(target: LOG_TARGET, "Starting node.");
        info!(target: LOG_TARGET, "[BN STARTING] Checking DHT bootstrap status before proceeding");
        let mut dht_events = shared.dht_event_stream.resubscribe();
        let bootstrap_timeout = sleep(shared.bootstrap_timeout);
        tokio::pin!(bootstrap_timeout);
        let mut timeout = bootstrap_timeout.fuse();
        let mut bootstrap_events_found = 0usize;
        loop {
            if shared.is_primary_bootstrap_complete {
                info!(target: LOG_TARGET, "[BN STARTING] Primary bootstrap already complete - skipping DHT event processing");
                break;
            }
            tokio::select! {
                result = dht_events.recv() => {
                    match result {
                        Ok(event_arc) => {
                            bootstrap_events_found = bootstrap_events_found.saturating_add(1);
                            let event = event_arc.deref();
                            match event {
                                DhtEvent::BootstrapMethodDetermined(method) => {
                                    let method_str = format!("{method}");
                                    info!(target: LOG_TARGET, "[BN STARTING] Found DHT BootstrapMethodDetermined event: {method_str}");
                                    if method_str == "ExistingPeers" {
                                        info!(target: LOG_TARGET, "[BN STARTING] DHT bootstrap completed via ExistingPeers - marking primary bootstrap complete");
                                        shared.set_primary_bootstrap_complete(true);
                                        break;
                                    }
                                },
                                DhtEvent::PrimaryBootstrapComplete => {
                                    info!(target: LOG_TARGET, "[BN STARTING] Found DHT PrimaryBootstrapComplete event - marking primary bootstrap complete");
                                    shared.set_primary_bootstrap_complete(true);
                                    break;
                                },
                                _ => {},
                            }
                        },
                        Err(broadcast::error::RecvError::Lagged(n)) => {
                            warn!(target: LOG_TARGET, "[BN STARTING] DHT event stream lagged by {n} events during startup");
                            // Continue processing in case there are still events available
                        },
                        Err(broadcast::error::RecvError::Closed) => {
                            warn!(target: LOG_TARGET, "[BN STARTING] DHT event stream closed during startup check");
                            break;
                        },
                    }
                }
                () = &mut timeout => {
                    warn!(target: LOG_TARGET, "[BN STARTING] Timeout while waiting for bootstrap events");
                    break;
                }
            }
        }

        info!(target: LOG_TARGET, "[BN STARTING] Processed {} DHT bootstrap events. Primary bootstrap complete: {}", bootstrap_events_found, shared.is_primary_bootstrap_complete);
        StateEvent::Initialized
    }
}

/// State management for Starting -> Listening. This state change occurs every time a node is restarted.
impl From<Starting> for Listening {
    fn from(_: Starting) -> Self {
        Default::default()
    }
}
