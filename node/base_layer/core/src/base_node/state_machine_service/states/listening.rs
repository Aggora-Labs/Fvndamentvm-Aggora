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

use std::{convert::TryFrom, time::Duration};

use log::*;
use serde::{Deserialize, Serialize};
use tari_common_types::chain_metadata::ChainMetadata;
use tari_utilities::epoch_time::EpochTime;
use tokio::time::{MissedTickBehavior, interval};

use crate::base_node::state_machine_service::{
    BaseNodeStateMachine,
    states::{StateEvent, StateInfo, events_and_states},
};

const LOG_TARGET: &str = "c::bn::state_machine_service::states::listening";

/// How often a `Listening` node re-reads the chain-model slot. On every shipped network the slot is filled before the machine
/// starts, so this decides nothing there; it keeps a node whose slot is filled later (a test) honest.
const SLOT_POLL_INTERVAL: Duration = Duration::from_secs(1);

/// This struct contains the info of the peer, and is used to serialised and deserialised.
///
/// Story 2.11: nothing writes it any more (its writer judged peers' LEGACY chain heights, meaningless on AGC), but the CLI's
/// `list-peers` and `list-connections` still deserialize it, so the type stays and those columns are empty.
#[derive(Serialize, Deserialize)]
pub struct PeerMetadata {
    pub metadata: ChainMetadata,
    pub last_updated: EpochTime,
}

impl PeerMetadata {
    pub fn to_bytes(&self) -> Vec<u8> {
        let size = usize::try_from(bincode::serialized_size(self).unwrap())
            .expect("The serialized size is larger than the platform allows");
        let mut buf = Vec::with_capacity(size);
        bincode::serialize_into(&mut buf, self).unwrap(); // this should not fail
        buf
    }
}

/// The state a started AGC node sits in. It is *synced* exactly when the chain-model slot is filled: the node got here because
/// the DHT bootstrapped (or the bounded wait ran out), and the chain itself is `agc_peer_sync`'s.
#[derive(Clone, Debug, PartialEq, Eq, Default)]
pub struct Listening {
    is_synced: bool,
}

impl Listening {
    pub fn new() -> Self {
        Default::default()
    }

    fn publish_status_info(&self, shared: &mut BaseNodeStateMachine) {
        shared.set_state_info(StateInfo::Listening(events_and_states::ListeningInfo::new(
            self.is_synced,
            0,
            0,
            false,
        )));
    }

    /// Re-read the slot; publish if the answer changed.
    fn refresh(&mut self, shared: &mut BaseNodeStateMachine) {
        let synced = shared.chain_model.is_set();
        if synced != self.is_synced {
            self.is_synced = synced;
            if synced {
                info!(target: LOG_TARGET, "The AGC chain model is installed; the node is synced");
            } else {
                warn!(target: LOG_TARGET, "The AGC chain model slot is empty; the node reports itself not synced");
            }
            self.publish_status_info(shared);
        }
    }

    /// Publish the state, then keep it current until the interrupt signal ends the machine (the caller selects on it).
    pub async fn next_event(&mut self, shared: &mut BaseNodeStateMachine) -> StateEvent {
        info!(target: LOG_TARGET, "Listening");
        self.is_synced = shared.chain_model.is_set();
        self.publish_status_info(shared);

        let mut poll = interval(SLOT_POLL_INTERVAL);
        poll.set_missed_tick_behavior(MissedTickBehavior::Skip);
        poll.tick().await;
        loop {
            poll.tick().await;
            self.refresh(shared);
        }
    }
}
