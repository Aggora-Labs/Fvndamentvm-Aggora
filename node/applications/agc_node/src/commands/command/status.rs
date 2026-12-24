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

use std::time::{Duration, Instant};

use anyhow::Error;
use async_trait::async_trait;
use clap::Parser;
use minotari_app_utilities::consts;
use tari_comms::connection_manager::SelfLivenessStatus;
use tari_core::chain_storage::chain_model_driver::DriverError;

use super::{CommandContext, HandleCommand};
use crate::commands::status_line::{StatusLine, StatusLineOutput};

/// Prints out the status of this node
#[derive(Debug, Parser)]
pub struct Args {
    #[clap(short, long, default_value_t = StatusLineOutput::StdOutAndLog)]
    output: StatusLineOutput,
}

#[async_trait]
impl HandleCommand<Args> for CommandContext {
    async fn handle_command(&mut self, args: Args) -> Result<(), Error> {
        self.status(args.output).await
    }
}

impl CommandContext {
    // converting u64 to i64 is okay as the this is only for viewing timestamps.
    #[allow(clippy::cast_possible_wrap)]
    #[allow(clippy::too_many_lines)]
    pub async fn status(&mut self, output: StatusLineOutput) -> Result<(), Error> {
        let mut full_log = false;
        if self.last_time_full.elapsed() > Duration::from_secs(120) {
            self.last_time_full = Instant::now();
            full_log = true;
        }

        let mut status_line = StatusLine::new();
        status_line.add_field("", format!("v{}", consts::APP_VERSION_NUMBER));
        status_line.add_field("", self.config.network());
        status_line.add_field("State", self.state_machine_info.borrow().state_info.short_desc());

        // Story 2.6y: the tip is the AGC chain model's. The block timestamp went with the legacy db reading.
        let tip = match self.chain_model.tip() {
            Ok(tip) => tip.map(|t| t.height.to_string()),
            Err(DriverError::NoChainModel) => None,
            Err(e) => return Err(e.into()),
        };
        // Story 4.8 (T3): the payment pool's configured byte limit (base_node.mempool_max_bytes), so a record of a run states the pool it ran with.
        status_line.add_field("PoolMax", crate::config::pool_limit_field(self.config.base_node.mempool_max_bytes));
        status_line.add_field("Tip", tip.unwrap_or_else(|| "none".to_string()));
        // Story 27.9: only when it looks wrong
        if let Some(clock) = crate::node_clock::published() {
            status_line.add_field("Clock", clock.status_word());
        }

        let conns = self.comms.connectivity().get_active_connections().await?;
        let (num_nodes, num_clients) = conns.iter().fold((0usize, 0usize), |(nodes, clients), conn| {
            if conn.peer_features().is_node() {
                (nodes.saturating_add(1), clients)
            } else {
                (nodes, clients.saturating_add(1))
            }
        });
        status_line.add_field("Connections", format!("{num_nodes}|{num_clients}"));
        // Story 20.25: the independence of the peers: in against out, distinct addresses and ranges, and the seen (tried) against unseen (new) rows. Advisory; no decision reads it.
        {
            let exempt = &self.config.base_node.p2p.dht.pool_group_exempt_cidrs;
            let rows = conns.iter().map(|c| crate::eclipse_view::row_of(c, exempt)).collect::<Vec<_>>();
            let (tried, new) = self.comms.peer_manager().address_table_sizes();
            status_line.add_field("Peers", crate::eclipse_view::summarize(&rows, tried, new).status_field());
        }
        // Story 16.27 (D-815 section 5): how many of the peers this node sees keep full blocks. Advisory; no decision reads it.
        status_line.add_field("full_block_peers", crate::archive_census::ArchiveCensus::global().counts());
        // Story 16.30 (D-823): the reasons for which this node did not send, or stopped sending, something it had; only the non-zero ones, and none when nothing was
        // dropped. The junk-proof defence's three (`junk.*`) come from its own counters when the node has a pool. Advisory; no decision reads it.
        let mut drops = crate::drop_counters::status_words();
        if let Some(j) = self.chain_model.driver().and_then(|d| d.junk_counters().ok()) {
            for (name, n) in [
                ("junk.peer_over_quota", j.dropped_peer_over_quota),
                ("junk.node_budget", j.dropped_node_budget),
                ("junk.contended_share", j.dropped_contended_share),
            ] {
                if n > 0 {
                    if !drops.is_empty() {
                        drops.push(' ');
                    }
                    drops.push_str(&format!("{name}={n}"));
                }
            }
        }
        if !drops.is_empty() {
            status_line.add_field("drops", drops);
        }
        let banned_peers = self.fetch_banned_peers().await?;
        status_line.add_field("Banned", banned_peers.len());

        let num_messages = self
            .dht_metrics_collector
            .get_total_message_count_in_timespan(Duration::from_secs(60))
            .await?;
        status_line.add_field("Messages (last 60s)", num_messages);

        let num_active_rpc_sessions = self.rpc_server.get_num_active_sessions().await?;
        status_line.add_field(
            "Rpc",
            format!(
                "{}/{}",
                num_active_rpc_sessions, self.config.base_node.p2p.rpc_max_simultaneous_sessions
            ),
        );

        match self.comms.liveness_status() {
            SelfLivenessStatus::Disabled => {},
            SelfLivenessStatus::Checking => {
                status_line.add("⏳️️");
            },
            SelfLivenessStatus::Unreachable => {
                status_line.add("️🔌");
            },
            SelfLivenessStatus::Live(latency) => {
                status_line.add(format!("⚡️ {latency:.2?}"));
            },
        }

        if full_log {
            status_line.add_field(
                "RandomX",
                format!(
                    "#{} with flags {:?}",
                    self.state_machine_info.borrow().randomx_vm_cnt,
                    self.state_machine_info.borrow().randomx_vm_flags
                ),
            );
        }

        let target = "base_node::app::status";
        match output {
            StatusLineOutput::StdOutAndLog => {
                println!("{status_line}");
                log::info!(target: target, "{status_line}");
            },
            StatusLineOutput::Log => log::info!(target: target, "{status_line}"),
        };
        Ok(())
    }
}
