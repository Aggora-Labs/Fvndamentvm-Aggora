// Copyright 2020. The Tari Project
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

use log::*;
use tari_comms_dht::Dht;
use tari_service_framework::{ServiceInitializationError, ServiceInitializer, ServiceInitializerContext, async_trait};
use tokio::sync::{broadcast, watch};

use crate::{
    base_node::state_machine_service::{
        handle::StateMachineHandle,
        state_machine::BaseNodeStateMachine,
        states::StatusInfo,
    },
    chain_storage::chain_model_driver::ChainModelHandle,
    proof_of_work::randomx_factory::RandomXFactory,
};

const LOG_TARGET: &str = "c::bn::state_machine_service::initializer";

pub struct BaseNodeStateMachineInitializer {
    chain_model: ChainModelHandle,
    randomx_factory: RandomXFactory,
}

impl BaseNodeStateMachineInitializer {
    pub fn new(chain_model: ChainModelHandle, randomx_factory: RandomXFactory) -> Self {
        Self {
            chain_model,
            randomx_factory,
        }
    }
}

#[async_trait]
impl ServiceInitializer for BaseNodeStateMachineInitializer {
    async fn initialize(&mut self, context: ServiceInitializerContext) -> Result<(), ServiceInitializationError> {
        trace!(target: LOG_TARGET, "Initializing Base Node State Machine Service");
        let (state_event_publisher, _) = broadcast::channel(500);
        let (status_event_sender, status_event_receiver) = watch::channel(StatusInfo::new());

        let handle = StateMachineHandle::new(
            state_event_publisher.clone(),
            status_event_receiver,
            context.get_shutdown_signal(),
        );
        context.register_handle(handle);

        let chain_model = self.chain_model.clone();
        let randomx_factory = self.randomx_factory.clone();

        context.spawn_when_ready(move |handles| async move {
            let dht = handles.expect_handle::<Dht>();
            let node = BaseNodeStateMachine::new(
                chain_model,
                dht.subscribe_dht_events(),
                status_event_sender,
                state_event_publisher,
                randomx_factory,
                handles.get_shutdown_signal(),
            );
            node.run().await;
            info!(target: LOG_TARGET, "Base Node State Machine Service has shut down");
        });
        debug!(target: LOG_TARGET, "Base Node State Machine Service initialized");

        Ok(())
    }
}
