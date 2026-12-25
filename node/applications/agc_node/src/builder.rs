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

use std::sync::Arc;

use log::*;
use minotari_app_grpc::tari_rpc::readiness_status::State as ReadinessState;
use tari_common::{
    configuration::Network,
    exit_codes::{ExitCode, ExitError},
};
use tari_comms::{CommsNode, peer_manager::NodeIdentity, protocol::rpc::RpcServerHandle};
use tari_comms_dht::Dht;
use tari_core::{
    base_node::{
        StateMachineHandle,
        state_machine_service::states::StatusInfo,
    },
    chain_storage::{agc_selector::{ChainModelError, ChainModelHost, HostOptions}, chain_model_driver::ChainModelHandle},
    consensus::BaseNodeConsensusManager,
    proof_of_work::randomx_factory::{NO_JIT_ENV, RandomXFactory, no_jit_requested},
};
use tari_p2p::services::liveness::LivenessHandle;
use tari_service_framework::ServiceHandles;
use tari_shutdown::ShutdownSignal;
use tokio::sync::watch;

use crate::{
    ApplicationConfig,
    DatabaseType,
    agc_state_ops::StartAgain,
    bootstrap::BaseNodeBootstrapper,
    consensus_constants_tracker::ConsensusConstantsTracker,
    grpc::readiness_grpc_server::ReadinessStatusHandler,
    legacy_retirement::MarkerState,
};

const LOG_TARGET: &str = "c::bn::initialization";

/// The base node context is a container for all the key structural pieces for the base node application, including the
/// communications stack, the node state machine and handles to the various services that are registered
/// on the comms stack.
pub struct BaseNodeContext {
    config: Arc<ApplicationConfig>,
    consensus_rules: BaseNodeConsensusManager,
    /// Story 2.6n (D-112 input 1): the AGC chain model's driver, held here (it was once held by the legacy `BlockchainDatabase`, deleted by Story 2.6t).
    chain_model: ChainModelHandle,
    /// What `legacy_retirement::startup_check` found (D-119): the cutover's presence rule and the retirement trigger read it.
    legacy_marker: MarkerState,
    base_node_comms: CommsNode,
    base_node_dht: Dht,
    base_node_handles: ServiceHandles,
}

impl BaseNodeContext {
    /// The handle to the AGC chain model's driver (empty when the node runs no other model).
    pub fn chain_model(&self) -> ChainModelHandle {
        self.chain_model.clone()
    }

    /// Whether the legacy `db` was already retired (`Retired`) or not (`Absent`), as found before anything else started.
    pub fn legacy_marker(&self) -> MarkerState {
        self.legacy_marker
    }

    /// Waits for shutdown of the base node state machine and comms.
    /// This call consumes the NodeContainer instance.
    pub async fn wait_for_shutdown(self) {
        self.state_machine().shutdown_signal().wait().await;
        info!(target: LOG_TARGET, "Waiting for communications stack shutdown");

        self.base_node_comms.wait_until_shutdown().await;
        info!(target: LOG_TARGET, "Communications stack has shutdown");
    }

    /// Return the node config
    pub fn config(&self) -> Arc<ApplicationConfig> {
        self.config.clone()
    }

    /// Returns the CommsNode.
    pub fn base_node_comms(&self) -> &CommsNode {
        &self.base_node_comms
    }

    /// Returns the liveness service handle
    pub fn liveness(&self) -> LivenessHandle {
        self.base_node_handles.expect_handle()
    }

    /// Returns the base node state machine
    pub fn state_machine(&self) -> StateMachineHandle {
        self.base_node_handles.expect_handle()
    }

    /// Returns this node's identity.
    pub fn base_node_identity(&self) -> Arc<NodeIdentity> {
        self.base_node_comms.node_identity()
    }

    /// Returns the base node DHT
    pub fn base_node_dht(&self) -> &Dht {
        &self.base_node_dht
    }

    /// Returns a handle to the comms RPC server
    pub fn rpc_server(&self) -> RpcServerHandle {
        self.base_node_handles.expect_handle()
    }

    /// Returns the configured network
    pub fn network(&self) -> Network {
        self.config.base_node.network
    }

    /// Returns the consensus rules
    pub fn consensus_rules(&self) -> &BaseNodeConsensusManager {
        &self.consensus_rules
    }

    /// Return the state machine channel to provide info updates
    pub fn get_state_machine_info_channel(&self) -> watch::Receiver<StatusInfo> {
        self.base_node_handles
            .expect_handle::<StateMachineHandle>()
            .get_status_info_watch()
    }

    pub fn get_report_grpc_error(&self) -> bool {
        self.config.base_node.report_grpc_error
    }
}

/// Sets up and initializes the base node, creating the context and database
/// ## Parameters
/// `app_config` - The configuration for the base node
/// `node_identity` - The node identity information of the base node
/// `interrupt_signal` - The signal used to stop the application
/// `readiness_status_handler` - Handles readiness status reporting for the base node
/// ## Returns
/// Result containing the NodeContainer, String will contain the reason on error
pub async fn configure_and_initialize_node(
    app_config: Arc<ApplicationConfig>,
    node_identity: Arc<NodeIdentity>,
    interrupt_signal: ShutdownSignal,
    readiness_status_handler: &ReadinessStatusHandler,
) -> Result<BaseNodeContext, ExitError> {
    let result = match &app_config.base_node.db_type {
        DatabaseType::Lmdb => {
            readiness_status_handler.send_readiness_status(ReadinessState::BuildingContextBlockchain);
            // Story 2.6n (D-106 section 4 item 4): the marker check. Story 2.13 (D-119): nothing in the node opens the legacy `db`
            // any more, so the check only decides what is on disk; its answer feeds the cutover's presence rule and the retirement
            // trigger (see `lib.rs`).
            let marker = crate::legacy_retirement::startup_check(&app_config.base_node.data_dir, &app_config.base_node.lmdb_path)
                .map_err(|e| ExitError::new(ExitCode::DatabaseError, e))?;
            readiness_status_handler.send_readiness_status(ReadinessState::BuildingContextBootstrap);
            let mut ctx = build_node_context(app_config, node_identity, interrupt_signal).await?;
            ctx.legacy_marker = marker;
            ctx
        },
    };
    Ok(result)
}

/// **Story 2.6e (D-94), moved here by Story 2.6f so a test can run it: the ONE start-up opening of AGC's chain model, and the one
/// place the result is put in the `ChainModelHandle` (Story 2.6n).** Story 2.6u removed the `agc_note_model` flag it used to
/// evaluate: AGC's note model is the only model on every network, so the slot is always filled or the node exits.
///
/// `select` takes the node's `data_dir` (NOT `lmdb_path`, which is `<data_dir>/db`), and the second environment is opened with the
/// node's own `lmdb` config; an AGC store that cannot be opened is a `DatabaseError` exit.
/// `ChainModelHost::start` is synchronous (it waits for the model's thread to open an LMDB store), so it runs under
/// `spawn_blocking` rather than on the async executor (D-95 (d)).
async fn install_chain_model(
    rules: &BaseNodeConsensusManager,
    base_node: &crate::BaseNodeConfig,
    randomx_factory: RandomXFactory,
) -> Result<ChainModelHandle, ExitError> {
    let (network, rules, data_dir, lmdb) =
        (base_node.network, rules.clone(), base_node.data_dir.clone(), base_node.lmdb.clone());
    // Story 6.4 (D-224): the operator's local policy; off unless asked. A peer can never set it.
    // Story 4.8 (T3): the pool's byte limit, local policy too; a value under one payment is refused here, by name, before any database opens.
    let mempool_max_bytes = crate::config::validate_mempool_max_bytes(base_node.mempool_max_bytes).map_err(|e| ExitError::new(ExitCode::ConfigError, e))?;
    let options = HostOptions { prune_proofs: base_node.prune_proofs, mempool_max_bytes: Some(mempool_max_bytes) };
    info!(target: LOG_TARGET, "Payment pool limit: {}", crate::config::pool_limit_field(base_node.mempool_max_bytes));
    // Story 16.27 (D-815 section 5): the choice, once, at start-up, in one line.
    let choice = crate::config::prune_choice_line(base_node.prune_proofs);
    info!(target: LOG_TARGET, "{choice}");
    println!("{choice}");
    let chain_model = tokio::task::spawn_blocking(move || ChainModelHost::start_with_options(network, rules, &data_dir, lmdb, randomx_factory, options))
        .await
        .map_err(|e| ExitError::new(ExitCode::DatabaseError, format!("the chain-model start-up task failed: {e}")))?
        .map_err(|e| chain_model_open_exit(&base_node.data_dir, e))?;
    let handle = ChainModelHandle::default();
    handle.set(Arc::new(chain_model));
    Ok(handle)
}

/// **Story 28.9:** the exit for a chain model that did not open. A data directory of another genesis or format is said plainly, with the one command that
/// starts again (`agc_state_ops::start_again`); every other failure is its own text.
fn chain_model_open_exit(data_dir: &std::path::Path, error: ChainModelError) -> ExitError {
    let Some(again) = crate::agc_state_ops::start_again(data_dir, &error) else {
        return ExitError::new(ExitCode::DatabaseError, error);
    };
    let StartAgain { why, command } = again;
    eprintln!(
        "\nThis node did not start. {why}\nNothing was changed or deleted. To start again, run this one command, then start the node as before:\n\n    {command}\n\n\
It sets the old chain aside and keeps it. The node's identity and settings stay, and no wallet file is touched.\n"
    );
    ExitError::new(ExitCode::DatabaseError, format!("{why} Nothing was changed or deleted. To start again, run: {command}"))
}

/// Constructs the base node context, this includes setting up the consensus manager, base node
/// and state machine
/// ## Parameters
/// `backend` - Backend interface
/// `app_config` - The configuration for the base node
/// `base_node_identity` - The node identity information of the base node
/// `interrupt_signal` - The signal used to stop the application
/// ## Returns
/// Result containing the BaseNodeContext, String will contain the reason on error
async fn build_node_context(
    app_config: Arc<ApplicationConfig>,
    base_node_identity: Arc<NodeIdentity>,
    interrupt_signal: ShutdownSignal,
) -> Result<BaseNodeContext, ExitError> {
    //---------------------------------- Chain model -------------------------------------------//
    trace!(
        target: LOG_TARGET,
        "Building base node context for {}  network", app_config.base_node.network
    );
    let rules = BaseNodeConsensusManager::builder(app_config.base_node.network)
        .build()
        .map_err(|e| ExitError::new(ExitCode::UnknownError, e))?;
    // Story 12.18: a hand-built config is refused here too (the file load already refused it).
    app_config.base_node.validate().map_err(|e| ExitError::new(ExitCode::ConfigError, e))?;
    // Story 12.2 (O-8): ONE factory, sized by `max_randomx_vms`, shared by the verifier (the chain model opens over it) and the
    // status the state machine reports (a clone shares the VMs), so the status describes the factory that actually verifies.
    // Story 16.32 (D-823): the node-local no-JIT switch (the slow-node profile of the ten-node harness). Same hashes, slower; never a validity rule.
    let (randomx_factory, randomx_line) = RandomXFactory::for_node(
        app_config.base_node.max_randomx_vms,
        no_jit_requested(std::env::var(NO_JIT_ENV).ok().as_deref()),
    );
    info!(target: LOG_TARGET, "{randomx_line}");
    eprintln!("{randomx_line}");
    let chain_model = install_chain_model(&rules, &app_config.base_node, randomx_factory.clone()).await?;

    // Check for consensus constants changes before starting the node
    let consensus_tracker = ConsensusConstantsTracker::new(&app_config.base_node.data_dir);
    let current_constants = rules.consensus_constants_vec();

    // bypassing for now as we will hit this, we are changing the epoch length of the ootle, but this wont impact any
    // current mainnet node if let Err(error_msg) = consensus_tracker.check_for_changes(current_constants,
    // current_height) {     error!(target: LOG_TARGET, "{}", error_msg);
    //     eprintln!("\n{}\n", error_msg);
    // }
    // remove this later
    if let Err(error_msg) = consensus_tracker.store_current(current_constants) {
        eprintln!("\n{}\n", error_msg);
    };

    //---------------------------------- Base Node  --------------------------------------------//
    trace!(target: LOG_TARGET, "Creating base node state machine.");

    let base_node_handles = BaseNodeBootstrapper {
        app_config: &app_config,
        node_identity: base_node_identity,
        chain_model: chain_model.clone(),
        randomx_factory,
        interrupt_signal: interrupt_signal.clone(),
    }
    .bootstrap()
    .await?;

    let base_node_comms = base_node_handles.expect_handle::<CommsNode>();
    let base_node_dht = base_node_handles.expect_handle::<Dht>();

    Ok(BaseNodeContext {
        config: app_config,
        consensus_rules: rules,
        chain_model,
        legacy_marker: MarkerState::Absent,
        base_node_comms,
        base_node_dht,
        base_node_handles,
    })
}

#[cfg(test)]
mod tests {
    use std::path::PathBuf;

    use tari_core::chain_storage::{agc_selector::agc_state_dir_in, chain_model_driver::ChainModelStatus};
    use tari_transaction_components::consensus::ConsensusConstantsBuilder;

    use super::*;
    use crate::BaseNodeConfig;

    const NET: Network = Network::LocalNet;

    fn rules() -> BaseNodeConsensusManager {
        BaseNodeConsensusManager::builder(NET)
            .add_consensus_constants(ConsensusConstantsBuilder::new(NET).build())
            .build()
            .expect("rules")
    }

    /// A config whose `data_dir` and `lmdb_path` are DIFFERENT, unrelated directories, so a call site that passes one for the other
    /// is visible on disk.
    fn config(root: &std::path::Path) -> BaseNodeConfig {
        let mut c = BaseNodeConfig::default();
        c.network = NET;
        c.data_dir = root.join("data");
        c.lmdb_path = root.join("elsewhere").join("db");
        std::fs::create_dir_all(&c.data_dir).unwrap();
        c
    }

    /// D-95 (a): the slot is filled THROUGH THE BUILDER'S OWN PATH. Fails if the handle's `set` is deleted
    /// from `install_chain_model` (the slot stays empty), and if `lmdb_path` replaces `data_dir` (the store lands in the wrong place).
    #[tokio::test]
    async fn install_chain_model_fills_the_slot_beside_the_data_dir() {
        let dir = tempfile::tempdir().unwrap();
        let cfg = config(dir.path());
        let handle = install_chain_model(&rules(), &cfg, RandomXFactory::default()).await.expect("install");
        assert!(handle.is_set(), "the slot must be filled");
        assert_eq!(handle.status(), ChainModelStatus::Healthy, "and it is a live, answering engine");
        assert!(agc_state_dir_in(&cfg.data_dir).is_dir(), "the store is <data_dir>/agc_state");
        let wrong: PathBuf = agc_state_dir_in(&cfg.lmdb_path);
        assert!(!wrong.exists() && !cfg.lmdb_path.exists(), "and NOT beside lmdb_path");
    }

    /// D-95 (b), rewritten by Story 2.6u (its flag-false half died with the flag): an AGC store that cannot be created becomes a
    /// `DatabaseError` EXIT, not a silent start. Here the node's `data_dir` is a regular file, so `<data_dir>/agc_state` cannot exist.
    #[tokio::test]
    async fn an_unopenable_agc_state_is_a_database_error_exit() {
        let dir = tempfile::tempdir().unwrap();
        let mut cfg = config(dir.path());
        let blocker = dir.path().join("a_file_not_a_dir");
        std::fs::write(&blocker, b"x").unwrap();
        cfg.data_dir = blocker;
        let e = install_chain_model(&rules(), &cfg, RandomXFactory::default()).await.expect_err("an unopenable store is refused");
        assert!(matches!(e.exit_code, ExitCode::DatabaseError), "{e}");
    }

    /// **Story 28.9:** a data directory that holds a chain of another genesis (a LocalNet chain, opened here as TestNet, whose genesis differs as a reset
    /// network's does) stops the start with the one command that starts again. Nothing is moved by the node; the command keeps every file, and after it the
    /// node opens on the same `data_dir`.
    #[tokio::test]
    async fn story_28_9_a_data_dir_of_another_genesis_names_the_one_command_and_that_command_starts_again() {
        let dir = tempfile::tempdir().unwrap();
        let mut cfg = config(dir.path());
        // A space and a quote in the path: the command is for a shell.
        cfg.data_dir = dir.path().join("an operator's data");
        std::fs::create_dir_all(&cfg.data_dir).unwrap();
        let old = install_chain_model(&rules(), &cfg, RandomXFactory::default()).await.expect("the old network");
        old.apply_genesis().expect("the old genesis");
        drop(old);
        std::fs::write(cfg.data_dir.join("kept"), b"x").unwrap();

        cfg.network = Network::TestNet;
        let new_rules = BaseNodeConsensusManager::builder(Network::TestNet).build().expect("rules");
        let e = install_chain_model(&new_rules, &cfg, RandomXFactory::default()).await.expect_err("another genesis");
        assert!(matches!(e.exit_code, ExitCode::DatabaseError), "{e}");
        let said = e.to_string();
        assert!(said.contains("starts from another genesis") && said.contains("test network reset") && said.contains("Nothing was changed or deleted"), "{said}");
        assert!(cfg.data_dir.join("kept").is_file() && agc_state_dir_in(&cfg.data_dir).is_dir(), "the node moved nothing");

        let command = said.split("To start again, run: ").nth(1).expect("a command").trim();
        assert!(command.starts_with("mv -- "), "{command}");
        let status = std::process::Command::new("sh").arg("-c").arg(command).status().expect("sh");
        assert!(status.success(), "{command}");
        assert!(!cfg.data_dir.exists(), "set aside");
        let aside: Vec<_> = std::fs::read_dir(dir.path())
            .unwrap()
            .map(|e| e.unwrap().path())
            .filter(|p| p.file_name().unwrap().to_string_lossy().starts_with("an operator's data.genesis-"))
            .collect();
        assert_eq!(aside.len(), 1, "{aside:?}");
        assert!(aside[0].join("kept").is_file() && agc_state_dir_in(&aside[0]).is_dir(), "and kept whole");

        std::fs::create_dir_all(&cfg.data_dir).unwrap();
        let again = install_chain_model(&new_rules, &cfg, RandomXFactory::default()).await.expect("a fresh start");
        assert_eq!(again.status(), ChainModelStatus::Healthy);
    }

    /// Story 28.9: another store format has the same cure; a failure that moving the directory aside does not cure keeps its own text.
    #[test]
    fn story_28_9_only_another_genesis_or_format_names_the_command() {
        use tari_core::chain_storage::agc_state::AgcStateError;
        let format = ChainModelError::State(AgcStateError::FormatMismatch { found: Some(15), expected: 16 });
        let e = chain_model_open_exit(std::path::Path::new("/srv/agc/data"), format);
        assert!(e.to_string().ends_with("To start again, run: mv -- '/srv/agc/data' '/srv/agc/data.format-15'"), "{e}");
        let other = ChainModelError::Unavailable("gone".into());
        let e = chain_model_open_exit(std::path::Path::new("/srv/agc/data"), other);
        assert!(!e.to_string().contains("mv -- ") && e.to_string().contains("gone"), "{e}");
    }
}
