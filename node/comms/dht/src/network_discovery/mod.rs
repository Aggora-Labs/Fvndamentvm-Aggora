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

//! # Network Discovery
//!
//! A state machine that attempts to discover more about the network by fetching peers from other peers.

#[cfg(test)]
mod test;

mod config;
pub use config::NetworkDiscoveryConfig;

mod discovering;

mod error;
pub use error::NetworkDiscoveryError;

mod initializing;
mod on_connect;
pub use on_connect::FIRST_CONTACT_PEER_ROWS;
#[cfg(test)]
pub(crate) use on_connect::absorb_first_contact_rows;
mod ready;
pub mod seed_strap;

pub mod state_machine;
pub use state_machine::{DhtNetworkDiscovery, DhtNetworkDiscoveryRoundInfo};

mod waiting;

/// Discovery closes the connection it has finished with, so that a seed is not kept busy by newcomers that have what they came for. It
/// leaves it open when the peer is allow-listed (pinned), or when something else is using it (a strong handle, or a request in progress
/// in either direction): closing that cuts the other user's work, and its peer is then the one blamed.
async fn close_if_unused(
    connectivity: &mut tari_comms::connectivity::ConnectivityRequester,
    conn: &mut tari_comms::PeerConnection,
    requester: &str,
) -> Result<bool, tari_comms::connection_manager::PeerConnectionError> {
    // A list that cannot be read is no reason to close
    let pinned = connectivity
        .get_allow_list()
        .await
        .map_or(true, |list| list.contains(conn.peer_node_id()));
    if pinned {
        return Ok(false);
    }
    conn.disconnect_once_idle(tari_comms::Minimized::Yes, requester).await
}
