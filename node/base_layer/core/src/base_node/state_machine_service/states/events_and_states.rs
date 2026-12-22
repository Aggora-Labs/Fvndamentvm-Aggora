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

use std::fmt::{Display, Error, Formatter};

use randomx_rs::RandomXFlag;

use crate::base_node::state_machine_service::states::{Listening, Shutdown, Starting};

/// The states the AGC node's machine passes through. Story 2.11 (D-117) replaced the legacy machine: `Waiting` (reachable only
/// from a `FallenBehind` that no AGC node emits) is gone with the legacy sync it paused for.
#[derive(Debug)]
pub enum BaseNodeState {
    Starting(Starting),
    Listening(Listening),
    Shutdown(Shutdown),
}

#[derive(Debug, Clone, PartialEq)]
pub enum StateEvent {
    /// The DHT has bootstrapped, or the bounded wait for it ran out.
    Initialized,
    FatalError(String),
    UserQuit,
}

impl<E: std::error::Error> From<E> for StateEvent {
    fn from(err: E) -> Self {
        Self::FatalError(err.to_string())
    }
}

impl Display for StateEvent {
    fn fmt(&self, f: &mut Formatter<'_>) -> Result<(), Error> {
        #[allow(clippy::enum_glob_use)]
        use StateEvent::*;
        match self {
            Initialized => write!(f, "Initialized"),
            FatalError(e) => write!(f, "Fatal Error - {e}"),
            UserQuit => write!(f, "User Termination"),
        }
    }
}

impl Display for BaseNodeState {
    fn fmt(&self, f: &mut Formatter<'_>) -> Result<(), Error> {
        #[allow(clippy::enum_glob_use)]
        use BaseNodeState::*;
        let s = match self {
            Starting(_) => "Initializing",
            Listening(..) => "Listening",
            Shutdown(_) => "Shutting down",
        };
        f.write_str(s)
    }
}

// Add BootstrapPhaseInfo struct
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct BootstrapPhaseInfo {
    pub current_round: usize,
    pub total_rounds: usize,
}
#[derive(Clone, Copy, Debug, PartialEq, Eq, Default)]
/// This struct contains info that is useful for external viewing of state info
pub struct ListeningInfo {
    pub synced: bool,
    pub initial_delay_connected_count: u64,
    pub initial_sync_peer_wait_count: u64,
    pub bootstrap_phase: Option<BootstrapPhaseInfo>,
    pub network_silence: bool,
}
impl Display for ListeningInfo {
    fn fmt(&self, fmt: &mut Formatter<'_>) -> Result<(), std::fmt::Error> {
        if self.network_silence {
            fmt.write_str("Node in listening state (Network Silence)\n")
        } else {
            fmt.write_str("Node in listening state\n")
        }
    }
}

impl ListeningInfo {
    /// Creates a new ListeningInfo
    pub const fn new(
        is_synced: bool,
        initial_delay_connected_count: u64,
        initial_sync_peer_wait_count: u64,
        network_silence: bool,
    ) -> Self {
        Self {
            synced: is_synced,
            initial_delay_connected_count,
            initial_sync_peer_wait_count,
            bootstrap_phase: None,
            network_silence,
        }
    }

    pub fn is_synced(&self) -> bool {
        self.synced
    }

    pub fn is_bootstrapping(&self) -> bool {
        self.bootstrap_phase.is_some()
    }

    pub fn initial_delay_connected_count(&self) -> u64 {
        self.initial_delay_connected_count
    }

    pub fn initial_sync_peer_wait_count(&self) -> u64 {
        self.initial_sync_peer_wait_count
    }

    pub fn is_network_silence(&self) -> bool {
        self.network_silence
    }
}

/// This enum will display all info inside of the state engine
#[derive(Debug, Clone, PartialEq)]
pub enum StateInfo {
    StartUp,
    Listening(ListeningInfo),
}

impl StateInfo {
    pub fn short_desc(&self) -> String {
        #[allow(clippy::enum_glob_use)]
        use StateInfo::*;
        match self {
            StartUp => "Starting up".to_string(),
            Listening(info) => {
                // NEW: Prioritize bootstrap display if active
                if let Some(bootstrap_info) = info.bootstrap_phase {
                    format!(
                        "Bootstrapping via seeds (Round {}/{})",
                        bootstrap_info.current_round, bootstrap_info.total_rounds
                    )
                } else if info.is_synced() {
                    if info.is_network_silence() {
                        "Listening (Network Silence)".to_string()
                    } else {
                        "Listening".to_string()
                    }
                } else {
                    format!(
                        "Waiting for peer data: {}/{}",
                        info.initial_delay_connected_count(),
                        info.initial_sync_peer_wait_count()
                    )
                }
            },
        }
    }

    pub fn is_synced(&self) -> bool {
        #[allow(clippy::enum_glob_use)]
        use StateInfo::*;
        match self {
            StartUp => false,
            Listening(info) => info.is_synced(),
        }
    }

    pub fn get_initial_connected_peers(&self) -> u64 {
        match self {
            StateInfo::Listening(info) => info.initial_delay_connected_count(),
            _ => 0,
        }
    }
}

impl Display for StateInfo {
    fn fmt(&self, f: &mut Formatter<'_>) -> Result<(), Error> {
        #[allow(clippy::enum_glob_use)]
        use StateInfo::*;
        match self {
            StartUp => write!(f, "Node starting up"),
            Listening(info) => write!(f, "Listening: {info}"),
        }
    }
}

/// This struct contains global state machine state and the info specific to the current State
#[derive(Debug, Clone, PartialEq)]
pub struct StatusInfo {
    pub bootstrapped: bool,
    pub state_info: StateInfo,
    pub randomx_vm_cnt: usize,
    pub randomx_vm_flags: RandomXFlag,
}

impl StatusInfo {
    pub fn new() -> Self {
        Self {
            bootstrapped: false,
            state_info: StateInfo::StartUp,
            randomx_vm_cnt: 0,
            randomx_vm_flags: RandomXFlag::FLAG_DEFAULT,
        }
    }
}

impl Default for StatusInfo {
    fn default() -> Self {
        Self::new()
    }
}

impl Display for StatusInfo {
    fn fmt(&self, f: &mut Formatter<'_>) -> Result<(), Error> {
        write!(f, "Bootstrapped: {}, {}", self.bootstrapped, self.state_info)
    }
}
