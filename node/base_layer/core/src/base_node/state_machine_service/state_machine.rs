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
use std::{future::Future, sync::Arc, time::Duration};

use futures::{future, future::Either};
use log::*;
use randomx_rs::RandomXFlag;
use serde::{Deserialize, Serialize};
use tari_common::configuration::serializers;
use tari_comms_dht::event::DhtEventReceiver;
use tari_shutdown::ShutdownSignal;
use tokio::sync::{broadcast, watch};

use crate::{
    base_node::{
        state_machine_service::{
            states,
            states::{BaseNodeState, StateEvent, StateInfo, StatusInfo},
        },
        sync::BlockchainSyncConfig,
    },
    chain_storage::chain_model_driver::ChainModelHandle,
    proof_of_work::randomx_factory::RandomXFactory,
};

/// How long `Starting` waits for the DHT to bootstrap before it moves on (a lone or first node has nobody to bootstrap from).
pub(super) const DHT_BOOTSTRAP_TIMEOUT: Duration = Duration::from_secs(120);

const LOG_TARGET: &str = "c::bn::base_node";

/// Configuration for the BaseNodeStateMachine.
#[derive(Clone, Serialize, Deserialize, Debug)]
#[serde(deny_unknown_fields)]
pub struct BaseNodeStateMachineConfig {
    pub blockchain_sync_config: BlockchainSyncConfig,
    /// The maximum amount of VMs that RandomX will be use
    /// The amount of blocks this node can be behind a peer before considered to be lagging (to test the block
    /// propagation by delaying lagging)
    pub blocks_behind_before_considered_lagging: u64,
    /// The amount of time this node can know about a stronger chain before considered to be lagging.
    /// This is to give a node time to receive the block via propagation, which is usually less network
    /// intensive. Be careful of setting this higher than the block time, which would potentially cause it
    /// to always be behind the network
    #[serde(with = "serializers::seconds")]
    pub time_before_considered_lagging: Duration,
    /// This is the amount of metadata events that a node will wait for before decide to start syncing for a peer,
    /// choosing the best peer out of the list
    pub initial_sync_peer_count: u64,
}

#[allow(clippy::derivable_impls)]
impl Default for BaseNodeStateMachineConfig {
    fn default() -> Self {
        Self {
            blockchain_sync_config: Default::default(),
            blocks_behind_before_considered_lagging: 1,
            time_before_considered_lagging: Duration::from_secs(10),
            initial_sync_peer_count: 5,
        }
    }
}

/// A Minotari full node, aka Base Node.
///
/// Story 2.11 (D-117): the legacy machine judged peers' legacy chain metadata and drove the legacy sync. On AGC it only waited for
/// one peer-metadata event and set `is_synced`, so it was REPLACED by this: `Starting` waits for the DHT, `Listening` reports
/// synced when the AGC chain-model slot is filled. The chain itself is `agc_peer_sync`'s, outside this machine.
///
/// This struct holds fields that will be used by all the various FSM state instances.
pub struct BaseNodeStateMachine {
    pub(super) chain_model: ChainModelHandle,
    pub(super) dht_event_stream: DhtEventReceiver,
    pub(super) bootstrap_timeout: Duration,
    pub(super) info: StateInfo,
    pub(super) status_event_sender: Arc<watch::Sender<StatusInfo>>,
    pub(super) randomx_factory: RandomXFactory,
    is_bootstrapped: bool,
    pub(super) is_primary_bootstrap_complete: bool,
    event_publisher: broadcast::Sender<Arc<StateEvent>>,
    interrupt_signal: ShutdownSignal,
}

impl BaseNodeStateMachine {
    // Instantiate a new Base Node.
    pub fn new(
        chain_model: ChainModelHandle,
        dht_event_stream: DhtEventReceiver,
        status_event_sender: watch::Sender<StatusInfo>,
        event_publisher: broadcast::Sender<Arc<StateEvent>>,
        randomx_factory: RandomXFactory,
        interrupt_signal: ShutdownSignal,
    ) -> Self {
        Self {
            chain_model,
            dht_event_stream,
            bootstrap_timeout: DHT_BOOTSTRAP_TIMEOUT,
            info: StateInfo::StartUp,
            event_publisher,
            status_event_sender: Arc::new(status_event_sender),
            randomx_factory,
            is_bootstrapped: false,
            is_primary_bootstrap_complete: false,
            interrupt_signal,
        }
    }

    /// Describe the Finite State Machine for the base node. This function describes _every possible_ state
    /// transition for the node given its current state and an event that gets triggered.
    pub fn transition(&self, state: BaseNodeState, event: StateEvent) -> BaseNodeState {
        #[allow(clippy::enum_glob_use)]
        use self::{BaseNodeState::*, StateEvent::*};
        match (state, event) {
            (Starting(s), Initialized) => Listening(s.into()),
            (_, FatalError(s)) => panic!("{}", s),
            (_, UserQuit) => Shutdown(states::Shutdown::with_reason("Shutdown initiated by user".to_string())),
            (s, e) => {
                warn!(
                    target: LOG_TARGET,
                    "No state transition occurs for event {e:?} in state {s}"
                );
                s
            },
        }
    }

    /// This function will publish the current StatusInfo to the channel
    pub fn publish_event_info(&self) {
        let status = StatusInfo {
            bootstrapped: self.is_bootstrapped(),
            state_info: self.info.clone(),
            randomx_vm_cnt: self.randomx_factory.get_count().unwrap_or(0),
            randomx_vm_flags: self.randomx_factory.get_flags().unwrap_or_default(),
        };

        if let Err(e) = self.status_event_sender.send(status) {
            debug!(target: LOG_TARGET, "Error broadcasting a StatusEvent update: {e}");
        }
    }

    /// Sets the StatusInfo.
    pub fn set_state_info(&mut self, info: StateInfo) {
        self.info = info;
        if self.info.is_synced() && !self.is_bootstrapped {
            debug!(target: LOG_TARGET, "Node has bootstrapped");
            self.is_bootstrapped = true;
        }
        self.publish_event_info();
    }

    pub fn is_bootstrapped(&self) -> bool {
        self.is_bootstrapped
    }

    pub fn get_randomx_vm_cnt(&self) -> usize {
        self.randomx_factory.get_count().unwrap_or_default()
    }

    pub fn get_randomx_vm_flags(&self) -> RandomXFlag {
        self.randomx_factory.get_flags().unwrap_or_default()
    }

    /// Start the base node runtime.
    pub async fn run(mut self) {
        use BaseNodeState::{Shutdown, Starting};
        let mut state = Starting(states::Starting);
        loop {
            if let Shutdown(reason) = &state {
                info!(
                    target: LOG_TARGET,
                    "Base Node state machine is shutting down because {reason}"
                );
                break;
            }

            let interrupt_signal = self.get_interrupt_signal();
            let next_state_future = self.next_state_event(&mut state);

            // Get the next `StateEvent`, returning a `UserQuit` state event if the interrupt signal is triggered
            let next_event = select_next_state_event(interrupt_signal, next_state_future).await;
            // Publish the event on the event bus
            let _size = self.event_publisher.send(Arc::new(next_event.clone()));
            trace!(
                target: LOG_TARGET,
                "Base Node event in State [{state}]:  {next_event}"
            );
            state = self.transition(state, next_event);
        }
    }

    /// Processes and returns the next `StateEvent`
    async fn next_state_event(&mut self, state: &mut BaseNodeState) -> StateEvent {
        #[allow(clippy::enum_glob_use)]
        use states::BaseNodeState::*;
        let shared_state = self;
        match state {
            Starting(s) => s.next_event(shared_state).await,
            Listening(s) => s.next_event(shared_state).await,
            Shutdown(_) => unreachable!("called get_next_state_event while in Shutdown state"),
        }
    }

    pub fn set_primary_bootstrap_complete(&mut self, complete: bool) {
        info!(
            target: LOG_TARGET,
            "[BN SM UPDATE] Setting primary_bootstrap_complete to {}. Was: {}. Current state: {}",
            complete,
            self.is_primary_bootstrap_complete,
            self.info.short_desc()
        );

        self.is_primary_bootstrap_complete = complete;

        if let StateInfo::Listening(mut info) = self.info.clone() {
            let had_bootstrap_phase = info.bootstrap_phase.is_some();
            if complete {
                info.bootstrap_phase = None;
            }
            self.set_state_info(StateInfo::Listening(info));

            info!(
                target: LOG_TARGET,
                "[BN SM UPDATE] Updated Listening state. Removed bootstrap_phase: {had_bootstrap_phase}. Console should now show 'Listening'"
            );
        } else {
            debug!(
                target: LOG_TARGET,
                "[BN SM UPDATE] Not in Listening state ({}), bootstrap_complete flag updated but UI unchanged",
                self.info.short_desc()
            );
        }
    }

    /// Return a copy of the `interrupt_signal` for this node. This is a `ShutdownSignal` future that will be ready when
    /// the node will enter a `Shutdown` state.
    pub fn get_interrupt_signal(&self) -> ShutdownSignal {
        self.interrupt_signal.clone()
    }
}

/// Polls both the interrupt signal and the given future. If the given future `state_fut` is ready first it's value is
/// returned, otherwise if the interrupt signal is triggered, `StateEvent::UserQuit` is returned.
async fn select_next_state_event<F, I>(interrupt_signal: I, state_fut: F) -> StateEvent
where
    F: Future<Output = StateEvent>,
    I: Future<Output = ()>,
{
    futures::pin_mut!(state_fut);
    futures::pin_mut!(interrupt_signal);
    // If future A and B are both ready `future::select` will prefer A
    match future::select(interrupt_signal, state_fut).await {
        Either::Left(_) => StateEvent::UserQuit,
        Either::Right((state, _)) => state,
    }
}

#[cfg(test)]
mod test {
    use tari_comms_dht::event::DhtEvent;
    use tari_shutdown::Shutdown;

    use super::*;
    use crate::chain_storage::chain_model_driver::SlotFiller;

    struct Rig {
        chain_model: ChainModelHandle,
        dht: broadcast::Sender<Arc<tari_comms_dht::event::DhtEvent>>,
        status: watch::Receiver<StatusInfo>,
        shutdown: Shutdown,
    }

    /// Spawn the machine and give it a moment, on the paused clock, to reach `Starting`'s DHT wait.
    async fn spawn_machine(slot_filled: bool) -> Rig {
        let chain_model = ChainModelHandle::default();
        if slot_filled {
            chain_model.set(Arc::new(SlotFiller));
        }
        let (dht, dht_rx) = broadcast::channel(16);
        let (status_tx, status) = watch::channel(StatusInfo::new());
        let (events, _) = broadcast::channel(16);
        let shutdown = Shutdown::new();
        let machine = BaseNodeStateMachine::new(
            chain_model.clone(),
            dht_rx,
            status_tx,
            events,
            RandomXFactory::default(),
            shutdown.to_signal(),
        );
        tokio::spawn(machine.run());
        tokio::time::sleep(Duration::from_millis(10)).await;
        Rig {
            chain_model,
            dht,
            status,
            shutdown,
        }
    }

    fn short_desc(rig: &Rig) -> String {
        rig.status.borrow().state_info.short_desc()
    }

    #[tokio::test(start_paused = true)]
    async fn it_reaches_listening_synced_when_the_dht_bootstraps_and_the_slot_is_set() {
        let rig = spawn_machine(true).await;
        assert_eq!(short_desc(&rig), "Starting up");
        assert!(!rig.status.borrow().bootstrapped);

        rig.dht.send(Arc::new(DhtEvent::PrimaryBootstrapComplete)).unwrap();
        tokio::time::sleep(Duration::from_millis(10)).await;

        let status = rig.status.borrow().clone();
        assert!(status.state_info.is_synced());
        assert!(status.bootstrapped);
        // The `up.sh` and `dual_aux.sh` contract: they grep the CLI line `State: Listening`.
        assert_eq!(status.state_info.short_desc(), "Listening");
        rig.shutdown.clone().trigger();
    }

    #[tokio::test(start_paused = true)]
    async fn it_reaches_listening_after_the_bootstrap_timeout_with_no_peers() {
        let rig = spawn_machine(true).await;

        tokio::time::sleep(DHT_BOOTSTRAP_TIMEOUT - Duration::from_secs(5)).await;
        assert_eq!(short_desc(&rig), "Starting up", "a lone node waits the whole bounded time");

        tokio::time::sleep(Duration::from_secs(10)).await;
        assert_eq!(short_desc(&rig), "Listening");
        assert!(rig.status.borrow().state_info.is_synced());
        assert!(rig.status.borrow().bootstrapped);
        rig.shutdown.clone().trigger();
    }

    #[tokio::test(start_paused = true)]
    async fn it_reports_not_synced_while_the_slot_is_empty_and_synced_once_it_fills() {
        let rig = spawn_machine(false).await;
        rig.dht.send(Arc::new(DhtEvent::PrimaryBootstrapComplete)).unwrap();
        tokio::time::sleep(Duration::from_millis(10)).await;

        let status = rig.status.borrow().clone();
        assert!(matches!(status.state_info, StateInfo::Listening(_)));
        assert!(!status.state_info.is_synced());
        assert!(!status.bootstrapped, "health is bootstrapped AND synced; an empty slot is neither");
        assert_ne!(status.state_info.short_desc(), "Listening");

        rig.chain_model.set(Arc::new(SlotFiller));
        tokio::time::sleep(Duration::from_secs(3)).await;
        assert_eq!(short_desc(&rig), "Listening");
        assert!(rig.status.borrow().bootstrapped);
        rig.shutdown.clone().trigger();
    }
}
