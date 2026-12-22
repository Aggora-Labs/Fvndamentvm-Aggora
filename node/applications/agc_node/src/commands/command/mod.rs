//  Copyright 2022, The Tari Project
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

mod add_peer;
mod ban_peer;
mod create_tls_certs;
mod dial_peer;
mod discover_peer;
mod get_chain_metadata;
mod get_network_stats;
mod get_peer;
mod get_state_info;
mod list_banned_peers;
mod list_connections;
mod list_peers;
mod ping_peer;
mod print_env;
mod quit;
mod reset_offline_peers;
mod status;
mod submit_checkpoint;
mod test_peer_liveness;
mod unban_all_peers;
mod version;
mod watch_command;
mod whoami;

use std::{
    str::FromStr,
    sync::Arc,
    time::{Duration, Instant},
};

use anyhow::{Error, anyhow};
use async_trait::async_trait;
use clap::{CommandFactory, FromArgMatches, Parser, Subcommand};
use strum::{EnumVariantNames, VariantNames};
use tari_comms::{
    CommsNode,
    NodeIdentity,
    peer_manager::{Peer, PeerManagerError},
    protocol::rpc::RpcServerHandle,
};
use tari_comms_dht::{DhtDiscoveryRequester, MetricsCollectorHandle};
use tari_core::{
    base_node::state_machine_service::states::StatusInfo,
    chain_storage::chain_model_driver::ChainModelHandle,
};
use tari_p2p::services::liveness::LivenessHandle;
use tari_shutdown::Shutdown;
use tokio::{sync::watch, time};
pub use watch_command::WatchCommand;

use crate::{
    ApplicationConfig,
    builder::BaseNodeContext,
    commands::{nom_parser::ParsedCommand, parser::FromHex},
};

#[derive(Debug, Parser)]
pub struct Args {
    #[clap(subcommand)]
    pub command: Command,
}

impl Args {
    pub fn is_quit(&self) -> bool {
        matches!(self.command, Command::Quit(_) | Command::Exit(_))
    }
}

#[derive(Debug, Subcommand, EnumVariantNames)]
#[strum(serialize_all = "kebab-case")]
pub enum Command {
    Version(version::Args),
    Status(status::Args),
    GetChainMetadata(get_chain_metadata::Args),
    GetPeer(get_peer::Args),
    ListPeers(list_peers::Args),
    DialPeer(dial_peer::Args),
    PingPeer(ping_peer::Args),
    ResetOfflinePeers(reset_offline_peers::Args),
    AddPeer(add_peer::ArgsAddPeer),
    TestPeerLiveness(test_peer_liveness::ArgsTestPeerLiveness),
    BanPeer(ban_peer::ArgsBan),
    UnbanPeer(ban_peer::ArgsUnban),
    UnbanAllPeers(unban_all_peers::Args),
    ListBannedPeers(list_banned_peers::Args),
    ListConnections(list_connections::Args),
    DiscoverPeer(discover_peer::Args),
    Whoami(whoami::Args),
    GetStateInfo(get_state_info::Args),
    SubmitCheckpoint(submit_checkpoint::Args),
    GetNetworkStats(get_network_stats::Args),
    CreateTlsCerts(create_tls_certs::Args),
    Quit(quit::Args),
    Exit(quit::Args),
    Watch(watch_command::Args),
    PrintEnv(print_env::Args),
}

impl Command {
    pub fn variants() -> Vec<String> {
        Command::VARIANTS.iter().map(|s| s.to_string()).collect()
    }
}

#[async_trait]
pub trait HandleCommand<T> {
    async fn handle_command(&mut self, args: T) -> Result<(), Error>;
}

pub struct CommandContext {
    pub config: Arc<ApplicationConfig>,
    discovery_service: DhtDiscoveryRequester,
    dht_metrics_collector: MetricsCollectorHandle,
    rpc_server: RpcServerHandle,
    base_node_identity: Arc<NodeIdentity>,
    comms: CommsNode,
    liveness: LivenessHandle,
    /// Story 2.6y: the chain readings (`status`, `get-chain-metadata`) come from the AGC chain model, not the legacy db.
    chain_model: ChainModelHandle,
    state_machine_info: watch::Receiver<StatusInfo>,
    last_time_full: Instant,
    pub shutdown: Shutdown,
    /// Config property overrides provided via `-p` args on the command line.
    pub config_property_overrides: Vec<(String, String)>,
}

impl CommandContext {
    pub fn new(ctx: &BaseNodeContext, shutdown: Shutdown, config_property_overrides: Vec<(String, String)>) -> Self {
        Self {
            config: ctx.config(),
            discovery_service: ctx.base_node_dht().discovery_service_requester(),
            dht_metrics_collector: ctx.base_node_dht().metrics_collector(),
            rpc_server: ctx.rpc_server(),
            base_node_identity: ctx.base_node_identity(),
            comms: ctx.base_node_comms().clone(),
            liveness: ctx.liveness(),
            chain_model: ctx.chain_model(),
            state_machine_info: ctx.get_state_machine_info_channel(),
            last_time_full: Instant::now(),
            shutdown,
            config_property_overrides,
        }
    }

    pub async fn handle_command_str(&mut self, line: &str) -> Result<Option<WatchCommand>, Error> {
        let args: Args = line.parse()?;
        if let Command::Watch(command) = args.command {
            Ok(Some(command))
        } else {
            let time_out = match args.command {
                // These commands should complete quickly, some of them like 'discover-peer' returns immediately
                // although the requested action can take a long time
                Command::Version(_) |
                Command::Whoami(_) |
                Command::AddPeer(_) |
                Command::BanPeer(_) |
                Command::UnbanAllPeers(_) |
                Command::UnbanPeer(_) |
                Command::GetPeer(_) |
                Command::ResetOfflinePeers(_) |
                Command::DialPeer(_) |
                Command::PingPeer(_) |
                Command::DiscoverPeer(_) |
                Command::ListPeers(_) |
                Command::ListBannedPeers(_) |
                Command::ListConnections(_) |
                Command::GetNetworkStats(_) |
                Command::GetChainMetadata(_) |
                Command::GetStateInfo(_) |
                Command::SubmitCheckpoint(_) |
                Command::Status(_) |
                Command::Watch(_) |
                Command::CreateTlsCerts(_) |
                Command::PrintEnv(_) |
                Command::Quit(_) |
                Command::Exit(_) => 30,
                // This test can potentially take a longer time and should be allowed to run longer
                Command::TestPeerLiveness(_) => 240,
            };
            let fut = self.handle_command(args.command);
            if let Err(e) = time::timeout(Duration::from_secs(time_out), fut).await? {
                return Err(Error::msg(format!("{e} ({time_out} s)")));
            };
            Ok(None)
        }
    }
}

impl FromStr for Args {
    type Err = Error;

    fn from_str(line: &str) -> Result<Self, Self::Err> {
        let args = ParsedCommand::parse(line)?;
        let matches = Args::command().no_binary_name(true).try_get_matches_from(args)?;
        let command = Args::from_arg_matches(&matches)?;
        Ok(command)
    }
}

#[async_trait]
impl HandleCommand<Command> for CommandContext {
    async fn handle_command(&mut self, command: Command) -> Result<(), Error> {
        match command {
            Command::Version(args) => self.handle_command(args).await,
            Command::Status(args) => self.handle_command(args).await,
            Command::GetChainMetadata(args) => self.handle_command(args).await,
            Command::GetPeer(args) => self.handle_command(args).await,
            Command::TestPeerLiveness(args) => self.handle_command(args).await,
            Command::GetStateInfo(args) => self.handle_command(args).await,
            Command::SubmitCheckpoint(args) => self.handle_command(args).await,
            Command::GetNetworkStats(args) => self.handle_command(args).await,
            Command::ListPeers(args) => self.handle_command(args).await,
            Command::DialPeer(args) => self.handle_command(args).await,
            Command::PingPeer(args) => self.handle_command(args).await,
            Command::AddPeer(args) => self.handle_command(args).await,
            Command::BanPeer(args) => self.handle_command(args).await,
            Command::UnbanPeer(args) => self.handle_command(args).await,
            Command::ResetOfflinePeers(args) => self.handle_command(args).await,
            Command::UnbanAllPeers(args) => self.handle_command(args).await,
            Command::DiscoverPeer(args) => self.handle_command(args).await,
            Command::ListConnections(args) => self.handle_command(args).await,
            Command::Whoami(args) => self.handle_command(args).await,
            Command::ListBannedPeers(args) => self.handle_command(args).await,
            Command::Quit(args) | Command::Exit(args) => self.handle_command(args).await,
            Command::Watch(args) => self.handle_command(args).await,
            Command::CreateTlsCerts(args) => self.handle_command(args).await,
            Command::PrintEnv(args) => self.handle_command(args).await,
        }
    }
}

impl CommandContext {
    async fn fetch_banned_peers(&self) -> Result<Vec<Peer>, PeerManagerError> {
        self.comms.peer_manager().get_banned_peers().await
    }
}

#[derive(Debug, Clone)]
pub enum TypeOrHex<T> {
    Type(T),
    Hex(FromHex<Vec<u8>>),
}

impl<T> FromStr for TypeOrHex<T>
where T: FromStr
{
    type Err = Error;

    fn from_str(s: &str) -> Result<Self, Self::Err> {
        if let Ok(t) = T::from_str(s) {
            Ok(Self::Type(t))
        } else {
            FromHex::from_str(s).map(Self::Hex).map_err(|_| {
                anyhow!(
                    "Argument was not a valid string for {} or hex value",
                    std::any::type_name::<T>()
                )
            })
        }
    }
}

/// Story 16.14 (DW-631): the console has no `check-for-updates` command, and `version` prints the version alone.
#[cfg(test)]
mod story_16_14_tests {
    use super::*;

    #[test]
    fn story_16_14_the_console_has_no_check_for_updates_command() {
        for line in ["check-for-updates", "check_for_updates"] {
            assert!(line.parse::<Args>().is_err(), "`{line}` parsed: the updater's command is back (Story 16.14, DW-631)");
        }
        assert!("version".parse::<Args>().is_ok(), "the version command must stay");
    }
}
