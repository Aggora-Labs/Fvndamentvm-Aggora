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

//! The AGC base node's state machine (Story 2.11, D-117: REPLACED, not retyped).
//!
//! ## Starting
//! The node waits for the DHT to bootstrap, or for a bounded timeout (a lone or first node has nobody to bootstrap from), and
//! moves to `Listening`.
//!
//! ## Listening
//! The node reports itself synced when the AGC chain-model slot is filled. The AGC chain is fetched by `agc_peer_sync` and
//! served by `agc_sync`, outside this machine; the legacy header/block sync states and `Waiting` (reachable only from a
//! legacy `FallenBehind`) were deleted with the legacy sync (Story 2.6q) and this story.
//!
//! ## Shutdown
//! Reject all new requests with a `Shutdown` message, complete current validations / tasks, flush all state if
//! required, and then shutdown.

pub mod events_and_states;
pub use events_and_states::{BaseNodeState, ListeningInfo, StateEvent, StateInfo, StatusInfo};

mod listening;
pub use listening::{Listening, PeerMetadata};

mod shutdown_state;
pub use shutdown_state::Shutdown;

mod starting_state;
pub use starting_state::Starting;
