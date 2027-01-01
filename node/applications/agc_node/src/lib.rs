// Copyright 2022. The Tari Project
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

// non-64-bit not supported
minotari_app_utilities::deny_non_64_bit_archs!();

#[macro_use]
mod table;

pub mod agc_state_ops;
mod agc_ban;
pub mod archive_census;
mod archive_search;
mod agc_block_relay;
mod agc_peer_sync;
#[cfg(test)]
mod agc_peer_sync_gate_tests;
#[cfg(test)]
mod agc_peer_sync_handoff_tests;
mod agc_sync_gate;
mod other_chain;
/// Story 20.20 (D-834): the doorway to the sync gate for the fuzz crate. The module exists only under the cargo feature `fuzzing`, which is off by default and named by no
/// manifest outside `fuzz/` (`fuzz/tests/story_20_20.rs` checks it); it re-exports items that are already `pub`, so what the node accepts or refuses is the same.
#[cfg(feature = "fuzzing")]
#[doc(hidden)]
pub mod fuzz_entry {
    pub use crate::agc_sync_gate::{
        dialled_grant_bound,
        Admit,
        Class,
        GateTicket,
        Lease,
        SyncGate,
        DIALLED_GRANT_BOUND,
        DIALLED_PERIOD,
        MAX_DIALLED_WAITERS,
        MAX_NO_PROGRESS_GRANTS,
        MAX_TURN,
        STRANGER_RANGE_INTERVAL,
        ZERO_WORK_LIMIT,
    };
}
mod agc_standing;
mod agc_range_penalty;
mod agc_anchors;
mod agc_pinned;
mod time_budgets;
pub mod print_constants;
pub mod seeds_file;
mod agc_relay;
pub mod critical_tasks;
pub mod data_dir_lock;
pub mod alerts;
pub mod drop_counters;
#[cfg(test)]
mod drop_table;
mod eclipse_view;
mod bootstrap;
mod bounded_listener;
mod builder;
pub mod authority_sign;
pub mod checkpoint_tool;
pub mod key_store;
pub mod city_ceremony;
pub mod keygen;
pub mod cli;
pub mod digest;
#[cfg(test)]
mod digest_guards;
#[cfg(test)]
mod digest_tests;
#[cfg(test)]
mod pair_wire_tests;
mod commands;
pub mod cutover;
pub mod legacy_retirement;
pub mod config;
mod consensus_constants_tracker;
#[cfg(test)]
mod consensus_register;
mod grpc;
mod grpc_method;
// Story 21.13 (D-835): the test tool that lies to wallets. A build without the feature compiles none of it.
#[cfg(feature = "localnet-lying-node")]
pub mod lying_node;
// Story 21.14 (D-835): the test tool on the wire between wallet and node (the example `agc_rewriter`). Same feature, so in no default build.
#[cfg(feature = "localnet-lying-node")]
pub mod rewriter;
pub mod surface;
// Story 19.14 (D-834, D-858): the merge-mining JSON-RPC port P2Pool polls; off unless `merge_mining_rpc_listen_address` is set.
pub mod merge_mining_rpc;
// Story 25.10 (DW-1393): `agc_miner`'s loop, what it waits out and what stops it.
pub mod miner_loop;
pub mod node_clock;
pub mod miner_pow;
pub mod miner_solve;
// Story 19.17a (D-834, D-914): the stamp `agc_miner --stamp` writes and the parents it is judged against (test tooling for the difficulty legs).
pub mod miner_stamp;
// Story 19.12 (D-834): the generator of the committed TestNet floor fixture (an ignored one-off, test clothing); not a test of the node.
#[cfg(test)]
mod story_19_12_gen;
pub mod panic_hook;
mod stop_signals;
#[cfg(feature = "metrics")]
mod metrics;
mod utils;

mod http;
use std::{process, sync::Arc};

use commands::{cli_loop::CliLoop, command::CommandContext};
use futures::FutureExt;
pub use grpc::agc_blocks::{BlockMeasure, ProtoCoinbase, check_template_coinbase, measure_block, merge_mining_hash_of, with_pow_data};
pub use grpc_method::GrpcMethod;
pub use http::HttpCacheConfig;
use log::*;
use minotari_app_grpc::{
    authentication::ServerAuthenticationInterceptor,
    tari_rpc::{
        self,
        base_node_server::SERVICE_NAME as BASE_NODE_GRPC_SERVICE_NAME,
        readiness_status::State as ReadinessState,
    },
    tls::identity::read_identity,
};
use minotari_app_utilities::common_cli_args::CommonCliArgs;
use tari_common::{
    MAX_GRPC_MESSAGE_SIZE,
    configuration::bootstrap::{ApplicationType, grpc_default_port},
    exit_codes::{ExitCode, ExitError},
};
use tari_common_types::grpc_authentication::GrpcAuthentication;
use tari_comms::{NodeIdentity, multiaddr::Multiaddr, utils::multiaddr::multiaddr_to_socketaddr};
use tari_core::base_node::{StateMachineHandle, state_machine_service::states::StatusInfo};
use tari_core::chain_storage::chain_model_driver::{ChainModelFatal, FATAL_EXIT_CODE_DEFAULT, FATAL_EXIT_CODE_POISONED};
use tari_shutdown::{Shutdown, ShutdownSignal};
use tokio::{
    task::{self, JoinHandle},
    time::timeout,
};
use tonic::{
    codegen::InterceptedService,
    transport::{Identity, Server, ServerTlsConfig},
};
use tonic_health::{ServingStatus, server::HealthReporter};

pub use crate::config::{ApplicationConfig, BaseNodeConfig, DatabaseType};
#[cfg(feature = "metrics")]
pub use crate::metrics::MetricsConfig;
use crate::{cli::Cli, grpc::readiness_grpc_server::ReadinessGrpcServer};

const LOG_TARGET: &str = "minotari::base_node::app";
const GRPC_HEALTH_OVERALL_SERVICE_NAME: &str = "";

pub async fn run_base_node(
    shutdown: Shutdown,
    node_identity: Arc<NodeIdentity>,
    config: Arc<ApplicationConfig>,
) -> Result<(), ExitError> {
    let data_dir = config.base_node.data_dir.clone();
    let data_dir_str = data_dir.clone().into_os_string().into_string().unwrap();

    let mut config_path = data_dir.clone();
    config_path.push("config.toml");

    let cli = Cli {
        common: CommonCliArgs {
            base_path: data_dir_str,
            config: config_path.into_os_string().into_string().unwrap(),
            log_config: None,
            log_path: None,
            network: None,
            config_property_overrides: vec![],
        },
        init: true,
        non_interactive_mode: true,
        watch: None,
        profile_with_tokio_console: false,
        mining_enabled: false,
        prune_proofs: false,
        grpc_enabled: false,
        grpc_address: None,
        second_layer_grpc_enabled: false,
        disable_splash_screen: true,
        print_env: false,
        print_constants: false,
        print_genesis_id: false,
        libtor_data_dir: None,
        repair_agc_state: None,
        confirm_repair: None,
        confirm_fresh_genesis: false,
    };

    run_base_node_with_cli(node_identity, config, cli, shutdown).await
}

/// **Story 12.27 (D-219): how long a graceful shutdown may take after the chain-model thread dies before the process ends itself.** A
/// hung thread can hold the shutdown too (DW-609: dropping the host joins it), so the exit is also forced.
pub const CHAIN_MODEL_HARD_EXIT_GRACE: std::time::Duration = std::time::Duration::from_secs(30);

/// **Story 12.17 (DW-576), 12.27: a node whose chain-model thread died (by panic, or by a stall the watchdog judged) must not look
/// alive.** Waits for that death (or for the node's own shutdown, then returns `None`); on a death it logs at `error`, triggers
/// `shutdown`, starts the hard-exit backstop, and returns the reason, which the caller turns into a non-zero exit with
/// [`chain_model_fatal_exit`].
pub async fn exit_when_chain_model_dies(
    fatal: Arc<tari_core::chain_storage::chain_model_driver::ChainModelFatal>,
    shutdown: Shutdown,
) -> Option<String> {
    exit_when_chain_model_dies_with(fatal, shutdown, CHAIN_MODEL_HARD_EXIT_GRACE, |code| std::process::exit(code)).await
}

/// [`exit_when_chain_model_dies`] with the grace and the exit supplied (tests inject both).
pub async fn exit_when_chain_model_dies_with(
    fatal: Arc<tari_core::chain_storage::chain_model_driver::ChainModelFatal>,
    shutdown: Shutdown,
    grace: std::time::Duration,
    exit: impl FnOnce(i32) + Send + 'static,
) -> Option<String> {
    let signal = shutdown.to_signal();
    tokio::select! {
        reason = fatal.wait() => {
            // Story 12.28 (checklist rule 4): the exit code follows the REASON at both exits (102 for a death or a stall, which the unit
            // restarts; 115 for a poisoned chain state, which it must not).
            let code = fatal.exit_code().unwrap_or(FATAL_EXIT_CODE_DEFAULT);
            // DW-626 (V12.27-3): nothing that can BLOCK (a log call into a full pipe or a hung disk) runs before the shutdown is triggered
            // and the backstop is spawned, and the backstop logs nothing before it exits.
            shutdown.trigger();
            critical_tasks::global().mark_dead(critical_tasks::CHAIN_MODEL_HOST, reason.clone());
            // A plain thread, not a task: a stuck runtime or a shutdown that waits on the hung thread must not stop it. A graceful exit
            // ends the process first and this never runs.
            let spawned = std::thread::Builder::new().name("agc-hard-exit".into()).spawn(move || {
                std::thread::sleep(grace);
                exit(code);
            });
            error!(target: LOG_TARGET, "The chain-model thread died ({reason}): the node cannot apply, sync or mine, so it is exiting with code {code}; a supervisor restarts it unless the code says not to");
            if let Err(e) = spawned {
                error!(target: LOG_TARGET, "The hard-exit backstop could not start ({e}); the shutdown must finish by itself");
            }
            Some(reason)
        },
        () = signal => None,
    }
}

/// What `run_base_node_with_cli` returns once the node has shut down: the non-zero exit if the chain-model thread died by panic, stall
/// or poison (read from the signal itself, so it cannot race the watcher's `Shutdown` trigger or lose to a concurrent shutdown),
/// otherwise `Ok(())`. The exit code follows the reason (Story 12.28).
pub fn chain_model_exit_status(
    fatal: Option<&tari_core::chain_storage::chain_model_driver::ChainModelFatal>,
) -> Result<(), ExitError> {
    match fatal.and_then(|f| f.reason().map(|r| (r, f.exit_code().unwrap_or(FATAL_EXIT_CODE_DEFAULT)))) {
        Some((reason, code)) => Err(chain_model_fatal_exit(&reason, code)),
        None => Ok(()),
    }
}

/// The non-zero exit a fatal chain-model signal ends the process with: `code` 115 is `DbInconsistentState` (a poisoned chain state, which
/// the unit does not restart), anything else `UnknownError` (102, which it does).
pub fn chain_model_fatal_exit(reason: &str, code: i32) -> ExitError {
    let exit = if code == FATAL_EXIT_CODE_POISONED { ExitCode::DbInconsistentState } else { ExitCode::UnknownError };
    ExitError::new(exit, format!("the chain-model thread died: {reason}"))
}

/// **Story 12.28 (V12.17-4, DW-609): the watcher spawn, extracted so a test can call it.** Given the driver's fatal signal (if it has
/// one), starts [`exit_when_chain_model_dies`] on the runtime and returns the signal for the exit line ([`finish_run`]).
pub fn spawn_chain_model_exit_watcher(fatal: Option<Arc<ChainModelFatal>>, shutdown: &Shutdown) -> Option<Arc<ChainModelFatal>> {
    spawn_chain_model_exit_watcher_with(fatal, shutdown, CHAIN_MODEL_HARD_EXIT_GRACE, |code| std::process::exit(code))
}

/// [`spawn_chain_model_exit_watcher`] with the hard-exit grace and the exit supplied (a test must not call the real `process::exit`).
pub fn spawn_chain_model_exit_watcher_with(
    fatal: Option<Arc<ChainModelFatal>>,
    shutdown: &Shutdown,
    grace: std::time::Duration,
    exit: impl FnOnce(i32) + Send + 'static,
) -> Option<Arc<ChainModelFatal>> {
    let fatal = fatal?;
    let watched = fatal.clone();
    let sd = shutdown.clone();
    tokio::spawn(async move {
        exit_when_chain_model_dies_with(watched, sd, grace, exit).await;
    });
    Some(fatal)
}

/// **Story 12.28 (V12.17-4, DW-609): the exit line, extracted so a test can call it.** Called once the node has shut down: a fired
/// fatal signal turns the run into `Err` with the signal's exit code, otherwise it says goodbye and returns `Ok`.
pub fn finish_run(fatal: Option<&ChainModelFatal>) -> Result<(), ExitError> {
    chain_model_exit_status(fatal)?;
    println!("Goodbye!");
    Ok(())
}

/// Sets up the base node and runs the cli_loop
#[allow(clippy::too_many_lines)]
pub async fn run_base_node_with_cli(
    node_identity: Arc<NodeIdentity>,
    config: Arc<ApplicationConfig>,
    cli: Cli,
    shutdown: Shutdown,
) -> Result<(), ExitError> {
    #[cfg(feature = "metrics")]
    {
        metrics::install(
            ApplicationType::BaseNode,
            &node_identity,
            &config.metrics,
            shutdown.to_signal(),
        );
    }

    // Story 21.13: a build that can lie to wallets runs on LocalNet alone; refused here too, before a database opens, for a caller that is not `main`.
    #[cfg(feature = "localnet-lying-node")]
    lying_node::check_start_env(config.base_node.network).map_err(|e| ExitError::new(ExitCode::ConfigError, e))?;

    // Without a terminal, SIGINT and SIGTERM stop the node in order. Listened for from here, so that a stop
    // asked for during the start is kept.
    let stop_requested = if cli.non_interactive_mode {
        Some(
            stop_signals::watch(stop_signals::STOP_HARD_EXIT_GRACE, |code| std::process::exit(code))
                .map_err(|e| ExitError::new(ExitCode::UnknownError, format!("cannot listen for stop signals: {e}")))?,
        )
    } else {
        None
    };

    let (grpc_address, auth, tls_identity) = prepare_grpc_params(&config).await?;

    let (readiness_grpc_server, readiness_handler) = ReadinessGrpcServer::new();
    let readiness_grpc_shutdown = Shutdown::new();
    let mut readiness_task: Option<JoinHandle<Result<(), anyhow::Error>>> = None;
    if config.base_node.grpc_enabled && config.base_node.grpc_readiness_enabled {
        // Story 18.13: the readiness server is critical until READY, when it is shut down on purpose (`readiness_grpc_shutdown`).
        let readiness_stop = readiness_grpc_shutdown.to_signal();
        let readiness_serve = run_grpc(
            readiness_grpc_server,
            grpc_address.clone(),
            auth.clone(),
            tls_identity.clone(),
            None,
            readiness_grpc_shutdown.to_signal(),
        );
        readiness_task = Some(task::spawn(async move {
            let result = readiness_serve.await;
            if !readiness_stop.is_triggered() {
                critical_tasks::global().mark_dead(critical_tasks::READINESS_GRPC, "ended before READY");
            }
            result
        }));
    } else {
        info!(target: LOG_TARGET, "Readiness gRPC server will not be started.");
    }
    readiness_handler.send_readiness_status(ReadinessState::StartingUp);

    // DW-165/DW-166: a node whose AGC chain state was poisoned and not repaired SAYS SO and does not start over it. The sidecar is
    // read without opening the store, so this works when the store is the thing that is broken.
    let agc_state_dir = agc_state_ops::agc_state_dir(&config.base_node);
    if let Err(reason) = agc_state_ops::check_not_poisoned(&agc_state_dir) {
        error!(target: LOG_TARGET, "AGC chain state poisoned: {reason}");
        readiness_handler.send_readiness_status(ReadinessState::ChainStatePoisoned);
        return Err(agc_state_ops::poisoned_exit(&agc_state_dir, &reason));
    }

    // Build, node, build!
    let ctx =
        builder::configure_and_initialize_node(config.clone(), node_identity, shutdown.to_signal(), &readiness_handler)
            .await?;

    // Story 2.6h (D-106 section 4 item 5), amended by D-119: the cutover. On a network that runs the AGC note model this gives the
    // engine its genesis ONCE (a restart finds a tip and applies nothing); an unretired legacy `db` directory refuses unless
    // `--confirm-fresh-genesis`.
    let legacy_db = config.base_node.lmdb_path.clone();
    let cutover_outcome =
        cutover::run_cutover(&ctx.chain_model(), &legacy_db, ctx.legacy_marker(), cli.confirm_fresh_genesis).await?;

    // Run, node, run!
    let context = CommandContext::new(&ctx, shutdown.clone(), cli.common.config_property_overrides.clone());
    // Story 2.6f (DW-230, decision (c)): the start-up is the one sender of CHAIN_STATE_STUCK / CHAIN_STATE_POISONED from the live
    // chain model, immediately before READY (see `agc_state_ops::readiness_for_status` for why READY -> 91 is not a transition).
    let gate_verdict = agc_state_ops::send_startup_chain_model_status(ctx.chain_model(), &readiness_handler).await;
    if let Err(e) = gate_verdict {
        // Shut the readiness server down GRACEFULLY so the 90/91 state just sent is served to its last reader, not dropped with the
        // listener; best effort and bounded.
        readiness_grpc_shutdown.trigger();
        if let Some(task) = readiness_task {
            let _ = timeout(std::time::Duration::from_secs(5), task).await;
        }
        return Err(e);
    }

    // DW-299 (D-119): the engine has a genesis and the status gate passed, so an unretired legacy `db` is retired now. Never earlier,
    // and never on the start whose cutover wrote the genesis (D-114 section 4): that start leaves it for the next healthy one.
    let retired = cutover::retire_legacy_if_present(
        &ctx.chain_model(),
        &config.base_node.data_dir,
        &legacy_db,
        ctx.legacy_marker(),
        &cutover_outcome,
    )
    .await;
    if let Err(e) = retired {
        // As for the gate above: a failed retirement exits, so shut the readiness server down gracefully, bounded.
        readiness_grpc_shutdown.trigger();
        if let Some(task) = readiness_task {
            let _ = timeout(std::time::Duration::from_secs(5), task).await;
        }
        return Err(e);
    }

    // Story 2.6h: on a node that runs the AGC note model, the loop that asks peers for their tip and syncs from a stronger one (2.6j
    // built the sync and said nothing calls it). A legacy node (empty slot) starts nothing.
    let mut chain_model_fatal = None;
    let mut standing_task = None;
    let mut anchors_task = None;
    if let Some(driver) = ctx.chain_model().driver() {
        // Story 12.17 (DW-576): the chain-model thread has no restart; if it dies by panic the node exits non-zero.
        chain_model_fatal = spawn_chain_model_exit_watcher(driver.fatal_signal(), &shutdown);
        // Story 9.9 (D-138): the send side of the relay, a task of its own, never part of the poll loop below.
        if let Some(relay) = agc_relay::spawn(driver.clone(), ctx.base_node_comms().clone(), shutdown.to_signal()) {
            let stop = shutdown.to_signal();
            critical_tasks::supervise(critical_tasks::TX_RELAY, relay, move || stop.is_triggered());
        }
        // Story 9.10 (D-139): the send side of the block push, a task of its own. The poll below stays as the fallback.
        let catch_up = agc_peer_sync::node_sync_gate().shared().catch_up.clone();
        if let Some(push) = agc_block_relay::spawn(driver.clone(), ctx.base_node_comms().clone(), shutdown.to_signal(), config.base_node.network, catch_up) {
            let stop = shutdown.to_signal();
            critical_tasks::supervise(critical_tasks::BLOCK_RELAY, push, move || stop.is_triggered());
        }
        // Story 12.4 (DW-257, DW-387): a fault has a consequence. The ban policy lives with the chain model (the junk defence and the item
        // lane report to it on the host's thread; the RPC doors consult it); this is where a ban reaches the connection.
        if let Some(policy) = driver.ban_policy() {
            let sync_cfg = &config.base_node.state_machine.blockchain_sync_config;
            let sink = agc_ban::ConnectivityBanSink::new(
                ctx.base_node_comms().connectivity(),
                tokio::runtime::Handle::current(),
                ctx.base_node_comms().node_identity().node_id().clone(),
                agc_peer_sync::node_range_penalties(),
            );
            agc_ban::install(&policy, sink, sync_cfg.ban_period, sync_cfg.short_ban_period);
        }
        // Story 12.3 (DW-322): `force_sync_peers` is honoured: when it names peers, the poll syncs from those only.
        let forced = agc_peer_sync::forced_sync_node_ids(config.base_node.force_sync_peers.as_slice())
            .map_err(|e| ExitError::new(ExitCode::ConfigError, e))?;
        // The list the listener and the RPC server read (`bootstrap.rs`); the sync gate's turn for strangers honours it too.
        let exempt = tari_comms::utils::cidr::parse_cidrs(&config.base_node.p2p.listener_per_ip_exempt_cidrs)
            .map_err(|e| ExitError::new(ExitCode::ConfigError, format!("Invalid listener_per_ip_exempt_cidrs: `{e}`")))?;
        // Story 16.20: the five alerts' sampler (a read-only view: peers, tip, health, the verifier-fault counter).
        // Story 17.25: the sampler is told the genesis stamp, so a node waiting at the genesis for the launch does not say `stale`.
        let genesis_stamp = tari_core::blocks::genesis_block::agc_genesis_timestamp(config.base_node.network);
        let sampler = alerts::spawn_sampler(driver.clone(), ctx.base_node_comms().connectivity(), shutdown.to_signal(), genesis_stamp, config.base_node.p2p.dht.pool_group_exempt_cidrs.clone());
        let stop = shutdown.to_signal();
        critical_tasks::supervise(critical_tasks::ALERT_SAMPLER, sampler, move || stop.is_triggered());
        // Story 20.14 (E14, DW-415): what this node learned about its peers survives a restart. Read BEFORE the sync loop starts, so the first
        // poll after a restart already knows whom it proved and whom it boxed or banned; a file that is wrong is refused by name and the node starts empty.
        let standing = agc_standing::start(
            agc_standing::StandingFile::in_data_dir(&config.base_node.data_dir, config.base_node.network),
            agc_peer_sync::node_standing_tables(driver.ban_policy()),
            driver.as_ref(),
            shutdown.to_signal(),
        );
        standing_task = Some(standing);
        // Story 20.15a (D-834): the peers this node dialled that served it are kept as anchors; the file was read before comms started
        // (`bootstrap.rs`), and `anchor_peers` made the connectivity actor dial them first. This task keeps the list current.
        let anchors = agc_anchors::start(
            agc_anchors::AnchorFile::in_data_dir(&config.base_node.data_dir, config.base_node.network),
            agc_anchors::AnchorFile::in_data_dir(&config.base_node.data_dir, config.base_node.network).take_loaded(),
            ctx.base_node_comms().connectivity(),
            ctx.base_node_comms().peer_manager(),
            agc_peer_sync::anchor_probes(driver.ban_policy()),
            shutdown.to_signal(),
        );
        anchors_task = Some(anchors);
        let sync = agc_peer_sync::spawn(driver, ctx.base_node_comms().clone(), shutdown.to_signal(), forced, exempt, config.base_node.network);
        // A loop that dies must not die silently: a node with no peer sync stays on a stale tip and says nothing (Story 18.13: and the health read says so).
        let stop = shutdown.to_signal();
        critical_tasks::supervise(critical_tasks::PEER_SYNC, sync, move || stop.is_triggered());
    }

    // Story 19.14 (D-834, D-858): the merge-mining port P2Pool polls. Off unless configured (nothing is read or bound); a configured port that cannot
    // start (no chain model, a non-loopback address without its flag, a bad or reused key file) stops the node by name rather than running without it.
    // Once started it is a critical task: its end outside a shutdown marks the node unhealthy.
    match merge_mining_rpc::start(&config.base_node, ctx.chain_model(), shutdown.to_signal()).await {
        Ok(Some((_, serving))) => {
            let stop = shutdown.to_signal();
            critical_tasks::supervise(critical_tasks::MERGE_MINING_RPC, serving, move || stop.is_triggered());
        },
        Ok(None) => debug!(target: LOG_TARGET, "The merge-mining JSON-RPC port is off (merge_mining_rpc_listen_address is not set)"),
        Err(e) => {
            // As for the gate above: shut the readiness server down gracefully, bounded, then exit with the configuration error.
            readiness_grpc_shutdown.trigger();
            if let Some(task) = readiness_task {
                let _ = timeout(std::time::Duration::from_secs(5), task).await;
            }
            return Err(ExitError::new(ExitCode::ConfigError, e));
        },
    }

    readiness_grpc_shutdown.trigger();
    if let Some(task) = readiness_task {
        // The readiness gRPC server listens on the same address as the main gRPC server,
        // so we MUST ensure its socket is fully released before binding the main server,
        // otherwise the main bind will fail with EADDRINUSE.
        const READINESS_SHUTDOWN_TIMEOUT: std::time::Duration = std::time::Duration::from_secs(5);
        // Keep an abort handle so that on timeout we can cancel the task and await its
        // termination, which guarantees the listener is dropped before we continue. Simply
        // dropping the JoinHandle does NOT cancel the task.
        let abort_handle = task.abort_handle();
        match timeout(READINESS_SHUTDOWN_TIMEOUT, task).await {
            Ok(Ok(Ok(()))) => {
                info!(target: LOG_TARGET, "Readiness gRPC server shutdown successfully");
            },
            Ok(Ok(Err(e))) => {
                error!(target: LOG_TARGET, "Readiness gRPC server returned an error: {e}");
            },
            Ok(Err(e)) => {
                error!(target: LOG_TARGET, "Readiness gRPC server task failed: {e}");
            },
            Err(_elapsed) => {
                error!(
                    target: LOG_TARGET,
                    "Readiness gRPC server shutdown did not complete in {:?}; aborting it to release the listener",
                    READINESS_SHUTDOWN_TIMEOUT
                );
                abort_handle.abort();
                // Yield once so the abort is observed and the task's listener is dropped
                // before we attempt to bind the main gRPC server on the same address.
                tokio::task::yield_now().await;
            },
        }
    }

    // Go, GRPC, go go
    let grpc = grpc::base_node_grpc_server::BaseNodeGrpcServer::from_base_node_context(&ctx, config.base_node.clone());

    if config.base_node.grpc_enabled {
        // Spawn the main gRPC server and keep its handle so a bind failure (e.g. EADDRINUSE)
        // is surfaced as a fatal startup error rather than silently disabling gRPC for the
        // lifetime of the process.
        let grpc_handle = task::spawn(run_grpc(
            grpc,
            grpc_address.clone(),
            auth.clone(),
            tls_identity,
            Some(ctx.state_machine()),
            shutdown.to_signal(),
        ));

        // Give the server a brief window to either bind successfully or fail. tonic does the
        // bind inside the future, so a successful bind means the future is still pending after
        // this short wait. A bind error returns essentially immediately.
        match timeout(std::time::Duration::from_millis(500), grpc_handle).await {
            Err(_still_running) => {
                // Still running after the wait → bind succeeded.
            },
            Ok(Ok(Ok(()))) => {
                // Server returned Ok before we even got here — only possible on immediate
                // shutdown signal, which would be unusual at this stage but is not an error.
                info!(target: LOG_TARGET, "GRPC server returned during startup window");
            },
            Ok(Ok(Err(e))) => {
                return Err(ExitError::new(
                    ExitCode::GrpcError,
                    format!("Failed to start gRPC server on {grpc_address}: {e}"),
                ));
            },
            Ok(Err(e)) => {
                return Err(ExitError::new(
                    ExitCode::GrpcError,
                    format!("gRPC server task panicked during startup: {e}"),
                ));
            },
        }
    }

    let main_loop = CliLoop::new(context, cli.watch, cli.non_interactive_mode);
    if cli.non_interactive_mode {
        println!("Node started in non-interactive mode (pid = {})", process::id());
    } else {
        info!(
            target: LOG_TARGET,
            "Node has been successfully configured and initialized. Starting CLI loop."
        );
    }
    if !config.base_node.force_sync_peers.is_empty() {
        warn!(
            target: LOG_TARGET,
            "Force Sync Peers have been set! This node will only sync to the nodes in this set."
        );
    }

    info!(target: LOG_TARGET, "Minotari base node has STARTED");
    // Only now, when everything is up, does a stop request shut the node down.
    if let Some(mut requested) = stop_requested {
        let shutdown = shutdown.clone();
        task::spawn(async move {
            requested.wait().await;
            shutdown.trigger();
            info!(target: LOG_TARGET, "Stop signal received. Shutting the node down.");
        });
    }
    main_loop.cli_loop(cli.disable_splash_screen).await;
    ctx.wait_for_shutdown().await;
    // Story 20.14: the standing file's task writes once more when the shutdown fires; give that write a moment to finish before the process ends.
    if let Some(task) = standing_task {
        if tokio::time::timeout(std::time::Duration::from_secs(5), task).await.is_err() {
            warn!(target: LOG_TARGET, "the standing file's final write did not finish in 5 s");
        }
    }

    if let Some(task) = anchors_task {
        if tokio::time::timeout(std::time::Duration::from_secs(5), task).await.is_err() {
            warn!(target: LOG_TARGET, "the anchors file's final write did not finish in 5 s");
        }
    }

    finish_run(chain_model_fatal.as_deref())
}

/// What the operator is told when gRPC listens on more than this machine (DW-2412). A warning and not a refusal: a wallet on another machine, over
/// TLS, is a supported setup.
fn outside_warning(address: std::net::SocketAddr) -> Option<String> {
    if address.ip().to_canonical().is_loopback() {
        return None;
    }
    Some(format!(
        "gRPC listens on {address}, which other machines may reach: whoever reaches it can call this node. It is meant for your own miner and \
         wallet. Keep it on 127.0.0.1 and use an SSH tunnel, or protect it with grpc_tls_enabled and grpc_authentication."
    ))
}

/// Runs the gRPC server
async fn run_grpc<T: tari_rpc::base_node_server::BaseNode>(
    grpc: T,
    grpc_address: Multiaddr,
    auth_config: GrpcAuthentication,
    tls_identity: Option<Identity>,
    health_state_machine: Option<StateMachineHandle>,
    interrupt_signal: ShutdownSignal,
) -> Result<(), anyhow::Error> {
    info!(target: LOG_TARGET, "Starting GRPC on {grpc_address}");

    let grpc_address = multiaddr_to_socketaddr(&grpc_address)?;
    let auth = ServerAuthenticationInterceptor::new(auth_config)
        .ok_or(anyhow::anyhow!("Unable to prepare server gRPC authentication"))?;

    let sized_server = minotari_app_grpc::tari_rpc::base_node_server::BaseNodeServer::new(grpc)
        .max_decoding_message_size(MAX_GRPC_MESSAGE_SIZE)
        .max_encoding_message_size(MAX_GRPC_MESSAGE_SIZE);
    let service = InterceptedService::new(sized_server, auth);

    let listener = tokio::net::TcpListener::bind(grpc_address).await.map_err(|err| {
        error!(target: LOG_TARGET, "GRPC cannot listen on {grpc_address}: {err}");
        err
    })?;
    if let Some(warning) = outside_warning(grpc_address) {
        warn!(target: LOG_TARGET, "{warning}");
    }
    let incoming = bounded_listener::BoundedListener::new(listener, "gRPC", Some(bounded_listener::GRPC_PATIENCE))
        .first_word_within(bounded_listener::GRPC_FIRST_WORD)
        .into_stream();

    let mut server_builder = if let Some(identity) = tls_identity {
        Server::builder().tls_config(ServerTlsConfig::new().identity(identity))?
    } else {
        Server::builder()
    };

    if let Some(state_machine_handle) = health_state_machine {
        let (mut health_reporter, health_service) = tonic_health::server::health_reporter();
        let mut status_watch = state_machine_handle.get_status_info_watch();
        let is_serving = is_grpc_health_serving(&status_watch.borrow_and_update());
        update_grpc_health_status(&mut health_reporter, is_serving).await;
        spawn_grpc_health_updater(health_reporter, status_watch, is_serving);

        server_builder
            .add_service(service)
            .add_service(health_service)
            .serve_with_incoming_shutdown(incoming, interrupt_signal.map(|_| ()))
            .await
    } else {
        server_builder
            .add_service(service)
            .serve_with_incoming_shutdown(incoming, interrupt_signal.map(|_| ()))
            .await
    }
    .map_err(|err| {
        error!(target: LOG_TARGET, "GRPC encountered an error: {err:?}");
        err
    })?;

    info!(target: LOG_TARGET, "Stopping GRPC");
    Ok(())
}

fn spawn_grpc_health_updater(
    mut health_reporter: HealthReporter,
    mut status_watch: tokio::sync::watch::Receiver<StatusInfo>,
    mut last_is_serving: bool,
) {
    task::spawn(async move {
        loop {
            if status_watch.changed().await.is_err() {
                break;
            }
            let is_serving = is_grpc_health_serving(&status_watch.borrow());
            if is_serving == last_is_serving {
                continue;
            }
            update_grpc_health_status(&mut health_reporter, is_serving).await;
            last_is_serving = is_serving;
        }
    });
}

async fn update_grpc_health_status(health_reporter: &mut HealthReporter, is_serving: bool) {
    health_reporter
        .set_service_status(GRPC_HEALTH_OVERALL_SERVICE_NAME, grpc_serving_status(is_serving))
        .await;
    health_reporter
        .set_service_status(BASE_NODE_GRPC_SERVICE_NAME, grpc_serving_status(is_serving))
        .await;
}

fn grpc_serving_status(is_serving: bool) -> ServingStatus {
    if is_serving {
        ServingStatus::Serving
    } else {
        ServingStatus::NotServing
    }
}

fn is_grpc_health_serving(status: &StatusInfo) -> bool {
    status.bootstrapped && status.state_info.is_synced()
}

/// Prepares the parameters required to call the `run_grpc` function
async fn prepare_grpc_params(
    config: &ApplicationConfig,
) -> Result<(Multiaddr, GrpcAuthentication, Option<Identity>), ExitError> {
    let grpc_address = config.base_node.grpc_address.clone().unwrap_or_else(|| {
        let port = grpc_default_port(ApplicationType::BaseNode, config.base_node.network);
        format!("/ip4/127.0.0.1/tcp/{port}").parse().unwrap()
    });

    let auth = config.base_node.grpc_authentication.clone();

    let mut tls_identity = None;
    if config.base_node.grpc_tls_enabled {
        tls_identity = read_identity(config.base_node.config_dir.clone())
            .await
            .map(Some)
            .map_err(|e| ExitError::new(ExitCode::TlsConfigurationError, e.to_string()))?;
    }

    Ok((grpc_address, auth, tls_identity))
}

#[cfg(test)]
mod tests {
    use minotari_app_grpc::tari_rpc::base_node_server::SERVICE_NAME as BASE_NODE_GRPC_SERVICE_NAME;
    use tari_core::base_node::state_machine_service::states::{
        StateInfo,
        StatusInfo,
        events_and_states::ListeningInfo,
    };
    use tonic::{Code, Request};
    use tonic_health::{
        ServingStatus,
        pb::{HealthCheckRequest, health_check_response, health_server::Health},
        server::HealthService,
    };

    use std::sync::Arc;

    use super::{ChainModelFatal, grpc_serving_status, is_grpc_health_serving};

    #[test]
    fn grpc_beyond_this_machine_is_warned_about() {
        for own in ["127.0.0.1:18142", "127.8.9.1:1", "[::1]:18142"] {
            assert_eq!(super::outside_warning(own.parse().unwrap()), None, "{own}");
        }
        for other in ["0.0.0.0:18142", "192.0.2.7:18142", "[::]:18142"] {
            let warning = super::outside_warning(other.parse().unwrap()).expect(other);
            assert!(warning.contains(other), "{warning}");
        }
    }

    fn status_info(bootstrapped: bool, state_info: StateInfo) -> StatusInfo {
        StatusInfo {
            bootstrapped,
            state_info,
            ..StatusInfo::default()
        }
    }

    fn expected_wire_status(status: ServingStatus) -> i32 {
        health_check_response::ServingStatus::from(status) as i32
    }

    async fn assert_health_status(service: &HealthService, service_name: &str, expected: ServingStatus) {
        let response = service
            .check(Request::new(HealthCheckRequest {
                service: service_name.to_string(),
            }))
            .await
            .unwrap()
            .into_inner();

        assert_eq!(response.status, expected_wire_status(expected));
    }

    async fn assert_health_service_not_registered(service: &HealthService, service_name: &str) {
        let err = service
            .check(Request::new(HealthCheckRequest {
                service: service_name.to_string(),
            }))
            .await
            .unwrap_err();

        assert_eq!(err.code(), Code::NotFound);
    }

    #[test]
    fn grpc_serving_status_maps_boolean_to_tonic_status() {
        assert_eq!(grpc_serving_status(true), ServingStatus::Serving);
        assert_eq!(grpc_serving_status(false), ServingStatus::NotServing);
    }

    #[test]
    fn grpc_health_is_serving_only_when_bootstrapped_and_synced() {
        let synced_listening = StateInfo::Listening(ListeningInfo::new(true, 0, 0, false));
        let unsynced_listening = StateInfo::Listening(ListeningInfo::new(false, 0, 1, false));

        assert!(is_grpc_health_serving(&status_info(true, synced_listening.clone())));
        assert!(!is_grpc_health_serving(&status_info(false, synced_listening)));
        assert!(!is_grpc_health_serving(&status_info(true, unsynced_listening)));
        assert!(!is_grpc_health_serving(&status_info(true, StateInfo::StartUp)));
    }

    #[tokio::test]
    async fn update_grpc_health_status_updates_overall_and_base_node_services() {
        let (mut health_reporter, _health_server) = tonic_health::server::health_reporter();
        let health_service = HealthService::from_health_reporter(health_reporter.clone());

        super::update_grpc_health_status(&mut health_reporter, false).await;

        assert_health_status(
            &health_service,
            super::GRPC_HEALTH_OVERALL_SERVICE_NAME,
            ServingStatus::NotServing,
        )
        .await;
        assert_health_status(&health_service, BASE_NODE_GRPC_SERVICE_NAME, ServingStatus::NotServing).await;
        assert_health_service_not_registered(&health_service, "unknown.service").await;

        super::update_grpc_health_status(&mut health_reporter, true).await;

        assert_health_status(
            &health_service,
            super::GRPC_HEALTH_OVERALL_SERVICE_NAME,
            ServingStatus::Serving,
        )
        .await;
        assert_health_status(&health_service, BASE_NODE_GRPC_SERVICE_NAME, ServingStatus::Serving).await;
    }

    /// Story 21.13: the lying node's marker is in a build only with its feature (the same scan finds it there, so a pass is not a scan that cannot see).
    #[test]
    fn story_21_13_the_lying_nodes_marker_is_compiled_only_with_its_feature() {
        let binary = std::fs::read(std::env::current_exe().expect("this test binary")).expect("readable");
        // Put together at run time, so this test does not carry the string it looks for.
        let marker = std::hint::black_box(["AGC-LOCALNET-LYING", "NODE-MARKER"]).join("-");
        let carries = |s: &str| binary.windows(s.len()).any(|w| w == s.as_bytes());
        assert_eq!(carries(&marker), cfg!(feature = "localnet-lying-node"));
        // The whole string the release-binary grep looks for, read at run time (`include_str!` would put it into this binary).
        let lib_sh = std::fs::read_to_string(concat!(env!("CARGO_MANIFEST_DIR"), "/../../../testnet/scripts/lib.sh")).expect("lib.sh");
        let grepped = lib_sh
            .lines()
            .find_map(|l| l.strip_prefix("LYING_NODE_MARKER=\"")?.strip_suffix('"'))
            .expect("lib.sh defines LYING_NODE_MARKER");
        assert!(grepped.starts_with(&marker), "{grepped}");
        assert_eq!(carries(grepped), cfg!(feature = "localnet-lying-node"));
        #[cfg(feature = "localnet-lying-node")]
        assert_eq!(grepped, crate::lying_node::LOCALNET_LYING_NODE_MARKER);
    }

    /// Story 12.27: a fatal signal whose graceful shutdown never finishes still ends the process, with the stall's exit code, once the
    /// grace has passed (the exit is injected here; in the node it is `process::exit`).
    #[tokio::test]
    async fn if_graceful_shutdown_hangs_the_process_still_exits_within_the_grace() {
        let fatal = std::sync::Arc::new(tari_core::chain_storage::chain_model_driver::ChainModelFatal::new());
        let shutdown = tari_shutdown::Shutdown::new();
        let (tx, rx) = std::sync::mpsc::channel();
        let grace = std::time::Duration::from_millis(300);
        let f = fatal.clone();
        let task = tokio::spawn(super::exit_when_chain_model_dies_with(f, shutdown, grace, move |code| {
            let _ = tx.send(code);
        }));
        // Before the signal: no exit, however long we wait.
        assert!(rx.recv_timeout(grace * 2).is_err(), "no exit before the signal");
        let fired = std::time::Instant::now();
        fatal.fire("test stall");
        // The shutdown is triggered but nothing ever completes it (a hung thread holds it): the backstop must still exit.
        assert_eq!(task.await.unwrap().as_deref(), Some("test stall"));
        let code = rx.recv_timeout(grace * 10).expect("the hard exit ran");
        assert_eq!(code, 102);
        assert!(fired.elapsed() >= grace, "not before the grace");
        assert!(fired.elapsed() < grace * 10, "within the grace (plus slack)");
    }

    /// Story 12.27: an ordinary shutdown (no death) never starts the backstop.
    #[tokio::test]
    async fn a_clean_shutdown_never_starts_the_hard_exit() {
        let fatal = std::sync::Arc::new(tari_core::chain_storage::chain_model_driver::ChainModelFatal::new());
        let shutdown = tari_shutdown::Shutdown::new();
        let (tx, rx) = std::sync::mpsc::channel();
        let sd = shutdown.clone();
        let task = tokio::spawn(super::exit_when_chain_model_dies_with(fatal, sd, std::time::Duration::from_millis(50), move |c| {
            let _ = tx.send(c);
        }));
        shutdown.trigger();
        assert_eq!(task.await.unwrap(), None);
        assert!(rx.recv_timeout(std::time::Duration::from_millis(400)).is_err());
    }

    /// **Story 12.28 (L1, V12.17-4).** The watcher spawn: a fired fatal signal triggers the node's shutdown, and the run then ends in a
    /// non-zero exit. RED if the spawn inside `spawn_chain_model_exit_watcher_with` is deleted (nothing ever triggers the shutdown).
    #[tokio::test]
    async fn the_exit_watcher_ends_the_process_nonzero_on_fatal() {
        let fatal = Arc::new(ChainModelFatal::new());
        let shutdown = tari_shutdown::Shutdown::new();
        let signal = shutdown.to_signal();
        let (tx, _rx) = std::sync::mpsc::channel();
        let returned = super::spawn_chain_model_exit_watcher_with(Some(fatal.clone()), &shutdown, std::time::Duration::from_secs(600), move |c| {
            let _ = tx.send(c);
        })
        .expect("a driver with a signal is watched");
        assert!(Arc::ptr_eq(&returned, &fatal), "the exit line reads the same signal");
        assert!(!signal.is_triggered(), "nothing fired yet");
        fatal.fire("test death");
        tokio::time::timeout(std::time::Duration::from_secs(5), signal).await.expect("the shutdown was triggered within 5 s");
        let err = super::chain_model_exit_status(Some(&returned)).expect_err("a fired signal is an error exit");
        assert_ne!(err.exit_code as i32, 0);
        // A driver with no signal is not watched.
        assert!(super::spawn_chain_model_exit_watcher_with(None, &shutdown, std::time::Duration::from_secs(1), |_| {}).is_none());
    }

    /// **Story 12.28 (L2, V12.17-4).** The exit line: after a CLEAN shutdown, a fired signal still turns the run into `Err`, and with the
    /// signal's own code (102 for a death, 115 for a poison); no signal, or an unfired one, is `Ok`. RED if the line is deleted.
    #[test]
    fn a_fired_fatal_makes_the_run_return_err_after_a_clean_shutdown() {
        assert!(super::finish_run(None).is_ok());
        assert!(super::finish_run(Some(&ChainModelFatal::new())).is_ok());
        let died = ChainModelFatal::new();
        died.fire("died");
        assert_eq!(super::finish_run(Some(&died)).expect_err("err").exit_code as i32, 102);
        let poisoned = ChainModelFatal::new();
        poisoned.fire_with_code("poisoned", 115);
        assert_eq!(super::finish_run(Some(&poisoned)).expect_err("err").exit_code as i32, 115);
    }

    /// **Story 12.28 (checklist rule 4).** The hard-exit backstop uses the REASON's code: a poison whose graceful shutdown hangs exits 115,
    /// not 102 (a stall stays 102, see the 12.27 test).
    #[tokio::test]
    async fn a_poison_with_a_hung_shutdown_hard_exits_115() {
        let fatal = Arc::new(ChainModelFatal::new());
        let (tx, rx) = std::sync::mpsc::channel();
        let task = tokio::spawn(super::exit_when_chain_model_dies_with(
            fatal.clone(),
            tari_shutdown::Shutdown::new(),
            std::time::Duration::from_millis(100),
            move |c| {
                let _ = tx.send(c);
            },
        ));
        fatal.fire_with_code("poisoned", 115);
        task.await.unwrap();
        assert_eq!(rx.recv_timeout(std::time::Duration::from_secs(5)).unwrap(), 115);
    }
}
