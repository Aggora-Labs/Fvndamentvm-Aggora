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

/// ⠀⠀⠀⠀⠀⠀⠀⠀⠀⠀⠀⠀⠀⣠⣶⣿⣿⣿⣿⣶⣦⣀⠀⠀⠀⠀⠀⠀⠀⠀⠀⠀⠀⠀⠀⠀⠀⠀⠀⠀⠀⠀⠀⠀⠀⠀⠀⠀⠀⠀⠀⠀⠀⠀⠀⠀⠀⠀⠀⠀⠀⠀⠀⠀⠀⠀⠀⠀⠀⠀⠀⠀⠀⠀⠀⠀⠀⠀⠀⠀
/// ⠀⠀⠀⠀⠀⠀⠀⠀⠀⢀⣤⣾⣿⡿⠋⠀⠀⠀⠀⠉⠛⠿⣿⣿⣶⣤⣀⠀⠀⠀⠀⠀⠀⢰⣿⣾⣾⣾⣾⣾⣾⣾⣾⣾⣿⠀⠀⠀⣾⣾⣾⡀⠀⠀⠀⠀⢰⣾⣾⣾⣾⣿⣶⣶⡀⠀⠀⠀⢸⣾⣿⠀⠀⠀⠀⠀⠀⠀⠀⠀
/// ⠀⠀⠀⠀⠀⠀⠀⠀⠀⣿⣿⣿⣿⣿⣶⣶⣤⣄⡀⠀⠀⠀⠀⠀⠉⠛⣿⣿⠀⠀⠀⠀⠀⠈⠉⠉⠉⠉⣿⣿⡏⠉⠉⠉⠉⠀⠀⣰⣿⣿⣿⣿⠀⠀⠀⠀⢸⣿⣿⠉⠉⠉⠛⣿⣿⡆⠀⠀⢸⣿⣿⠀⠀⠀⠀⠀⠀⠀⠀⠀
/// ⠀⠀⠀⠀⠀⠀⠀⠀⠀⣿⣿⠀⠀⠀⠈⠙⣿⡿⠿⣿⣿⣿⣶⣶⣤⣤⣿⣿⠀⠀⠀⠀⠀⠀⠀⠀⠀⠀⣿⣿⡇⠀⠀⠀⠀⠀⢠⣿⣿⠃⣿⣿⣷⠀⠀⠀⢸⣿⣿⣀⣀⣀⣴⣿⣿⠃⠀⠀⢸⣿⣿⠀⠀⠀⠀⠀⠀⠀⠀⠀
/// ⠀⠀⠀⠀⠀⠀⠀⠀⠀⣿⣿⣤⠀⠀⠀⢸⣿⡟⠀⠀⠀⠀⠀⠉⣽⣿⣿⠟⠀⠀⠀⠀⠀⠀⠀⠀⠀⠀⣿⣿⡇⠀⠀⠀⠀⠀⣿⣿⣿⣤⣬⣿⣿⣆⠀⠀⢸⣿⣿⣿⣿⣿⡿⠟⠉⠀⠀⠀⢸⣿⣿⠀⠀⠀⠀⠀⠀⠀⠀⠀
/// ⠀⠀⠀⠀⠀⠀⠀⠀⠀⠀⠙⣿⣿⣤⠀⢸⣿⡟⠀⠀⠀⣠⣾⣿⡿⠋⠀⠀⠀⠀⠀⠀⠀⠀⠀⠀⠀⠀⣿⣿⡇⠀⠀⠀⠀⣾⣿⣿⠿⠿⠿⢿⣿⣿⡀⠀⢸⣿⣿⠙⣿⣿⣿⣄⠀⠀⠀⠀⢸⣿⣿⠀⠀⠀⠀⠀⠀⠀⠀⠀
/// ⠀⠀⠀⠀⠀⠀⠀⠀⠀⠀⠀⠀⠙⣿⣿⣼⣿⡟⣀⣶⣿⡿⠋⠀⠀⠀⠀⠀⠀⠀⠀⠀⠀⠀⠀⠀⠀⠀⣿⣿⡇⠀⠀⠀⣰⣿⣿⠃⠀⠀⠀⠀⣿⣿⣿⠀⢸⣿⣿⠀⠀⠙⣿⣿⣷⣄⠀⠀⢸⣿⣿⠀⠀⠀⠀⠀⠀⠀⠀⠀
/// ⠀⠀⠀⠀⠀⠀⠀⠀⠀⠀⠀⠀⠀⠀⠙⣿⣿⣿⣿⠛⠀⠀⠀⠀⠀⠀⠀⠀⠀⠀⠀⠀⠀⠀⠀⠀⠀⠀⠀⠀⠀⠀⠀⠀⠀⠀⠀⠀⠀⠀⠀⠀⠀⠀⠀⠀⠀⠀⠀⠀⠀⠀⠀⠀⠀⠀⠀⠀⠀⠀⠀⠀⠀⠀⠀⠀⠀⠀⠀⠀
/// ⠀⠀⠀⠀⠀⠀⠀⠀⠀⠀⠀⠀⠀⠀⠀⠀⠙⠁⠀⠀⠀⠀⠀⠀⠀⠀⠀
///
/// # Minotari Base Node
///
/// The Minotari Base Node is a major application in the Tari Network
///
/// ## Running the Minotari Base Node
///
/// Tor needs to be started first
/// ```
/// tor --allow-missing-torrc --ignore-missing-torrc \
///  --clientonly 1 --socksport 9050 --controlport 127.0.0.1:9051 \
///  --log "warn stdout" --clientuseipv6 1
/// ```
///
/// For the first run
/// `cargo run agc_node -- --init
///
/// Subsequent runs
/// `cargo run agc_node`
///
/// ## Commands
///
/// `help` - Displays a list of commands
/// `get-balance` - Displays the balance of the wallet (available, pending incoming, pending outgoing)
/// `send-minotari` - Sends Minotari, the amount needs to be specified, followed by the destination (public key or
/// emoji id) and an optional message `get-chain-metadata` - Lists information about the blockchain of this Base
/// Node `list-peers` - Lists information about peers known by this base node
/// `ban-peer` - Bans a peer
/// `unban-peer` - Removes a ban for a peer
/// `list-connections` - Lists active connections to this Base Node
/// `discover-peer` - Attempts to discover a peer on the network, a public key or emoji id needs to be specified
/// `whoami` - Displays identity information about this Base Node and it's wallet
/// `quit` - Exits the Base Node
/// `exit` - Same as quit
use std::{
    process,
    sync::Arc,
};

use clap::Parser;
use log::*;
use minotari_app_utilities::{consts, identity_management::setup_node_identity, utilities::setup_runtime};
use agc_node::{ApplicationConfig, cli::Cli, run_base_node_with_cli};
use tari_common::{exit_codes::{ExitCode, ExitError}, initialize_logging, load_configuration, print_env_vars};
use tari_comms::peer_manager::PeerFeatures;
#[cfg(all(unix, feature = "libtor"))]
use tari_libtor::tor::Tor;
use tari_shutdown::Shutdown;
#[cfg(feature = "dhat-heap")]
#[global_allocator]
static ALLOC: dhat::Alloc = dhat::Alloc;

const LOG_TARGET: &str = "minotari::base_node::app";

/// Application entry point
fn main() {
    #[cfg(feature = "dhat-heap")]
    let dhat_profiler = dhat::Profiler::new_heap();
    #[cfg(feature = "dhat-heap")]
    println!("\n\nDHAT: Profiling enabled. Run `dhat-heap` to view the results.\n\n");

    // Story 12.6: the hook logs and returns; a panic ends its task, not the process.
    agc_node::panic_hook::install_panic_hook();

    if let Err(err) = main_inner() {
        eprintln!("{err:?}");
        let exit_code = err.exit_code;
        if let Some(hint) = exit_code.hint() {
            eprintln!("{hint}");
            eprintln!();
        }
        error!(
            target: LOG_TARGET,
            "Exiting with code ({}): {:?}", exit_code as i32, err
        );
        #[cfg(feature = "dhat-heap")]
        drop(dhat_profiler);
        process::exit(exit_code as i32);
    }

    #[cfg(feature = "dhat-heap")]
    {
        println!("\nCtrl-C pressed, exiting...\n");
        drop(dhat_profiler);
    }
}

fn main_inner() -> Result<(), ExitError> {
    let cli = Cli::parse();

    // Handle --print-env before doing anything else so it works even without a valid config
    if cli.print_env {
        print_env_vars(&cli.common.config_property_overrides);
        return Ok(());
    }

    // Story 16.31 (D-823): read-only; before the logger, the config and every store.
    if cli.print_constants {
        println!("{}", agc_node::print_constants::print_constants(cli.common.network));
        return Ok(());
    }

    // Story 28.7: read-only, like the flag above.
    if cli.print_genesis_id {
        let network = cli.common.network.unwrap_or_default();
        let id = tari_core::blocks::genesis_block::agc_genesis_id(network);
        println!("{}", id.iter().map(|b| format!("{b:02x}")).collect::<String>());
        return Ok(());
    }

    let base_path = cli.common.get_base_path();
    initialize_logging(
        &cli.common.log_config_path("base_node"),
        cli.common.log_path.as_ref().unwrap_or(&base_path),
        include_str!("../log4rs_sample.yml"),
    )?;

    info!(
        target: LOG_TARGET,
        "Starting Minotari Base Node version: {}",
        consts::APP_VERSION
    );

    let config_path = cli.common.config_path();
    let cfg = load_configuration(config_path, true, cli.non_interactive_mode, &cli, cli.common.network)?;

    if cli.profile_with_tokio_console {
        console_subscriber::init();
    }

    #[cfg(all(unix, feature = "libtor"))]
    let mut config = ApplicationConfig::load_from(&cfg).inspect_err(|e| {
        if e.is_unknown_field_error() {
            eprintln!(
                "⚠️  Configuration error: an environment variable or -p override references an unrecognized config \
                 field.\n    Run with --print-env to inspect active environment variables and -p overrides."
            );
        }
    })?;
    #[cfg(not(all(unix, feature = "libtor")))]
    let mut config = ApplicationConfig::load_from(&cfg).map_err(|e| {
        if e.is_unknown_field_error() {
            eprintln!(
                "⚠️  Configuration error: an environment variable or -p override references an unrecognized config \
                 field.\n    Run with --print-env to inspect active environment variables and -p overrides."
            );
        }
        e
    })?;
    debug!(target: LOG_TARGET, "Using base node configuration: {config:?}");

    // Story 22.18 (D-853): a Tor setting is honoured or refused HERE, before an identity is written or a store is opened.
    agc_node::config::refuse_tor_settings(&cfg, &config.base_node, cli.libtor_data_dir.is_some(), cfg!(feature = "libtor"))
        .map_err(|e| ExitError::new(ExitCode::ConfigError, e))?;

    // Story 8.7d (D-206): a build carrying the LocalNet Foundation signer (a published, worthless key; the `localnet-foundation-signer`
    // feature, off in every release profile) is honoured on LocalNet alone. On any other network it refuses to start HERE, before an
    // identity is made, a legacy database is created or the chain model opens its store.
    tari_core::chain_storage::agc_selector::check_start_network(config.base_node.network)
        .map_err(|e| ExitError::new(ExitCode::ConfigError, e))?;
    // Story 21.13 (D-835): and a build that can lie to wallets (`localnet-lying-node`, off in every release profile), here for the same reason.
    #[cfg(feature = "localnet-lying-node")]
    agc_node::lying_node::check_start_env(config.base_node.network).map_err(|e| ExitError::new(ExitCode::ConfigError, e))?;

    // DW-1072: one process at a time holds the data directory, the repair command included. Held until this function returns.
    let _data_dir = agc_node::data_dir_lock::take(&config.base_node.data_dir)
        .map_err(|e| ExitError::new(ExitCode::DatabaseError, e))?;

    // Story 2.6d (DW-165, DW-167): the operator's repair of the AGC chain state. It needs no identity and no network.
    if let Some(height) = cli.repair_agc_state {
        let dir = agc_node::agc_state_ops::agc_state_dir(&config.base_node);
        let text = agc_node::agc_state_ops::run_repair_command(
            config.base_node.network,
            &dir,
            height,
            cli.confirm_repair,
            // The same config the node opens this store with (Story 2.6f, D-95 (c)).
            config.base_node.lmdb.clone(),
        )?;
        println!("{text}");
        return Ok(());
    }

    // Story 29.2: the first contacts named in `seeds.toml` beside the settings. A wrong file stops the start here, by name.
    agc_node::seeds_file::add_from_file(&mut config.peer_seeds, &cli.common.config_path())
        .map_err(|e| ExitError::new(ExitCode::ConfigError, e))?;

    // Load or create the Node identity
    let node_identity = setup_node_identity(
        &config.base_node.identity_file,
        config.base_node.p2p.public_addresses.clone().into_vec(),
        cli.non_interactive_mode || cli.init,
        PeerFeatures::COMMUNICATION_NODE,
        config.base_node.p2p.transport.transport_type,
    )?;

    if cli.init {
        info!(target: LOG_TARGET, "Default configuration created. Done.");
        return Ok(());
    }

    // The shutdown trigger for the system
    let shutdown = Shutdown::new();

    // Set up the Tokio runtime
    let runtime = setup_runtime()?;

    // Run our own Tor instance, if configured
    // This is currently only possible on linux/macos
    #[cfg(all(unix, feature = "libtor"))]
    if config.base_node.use_libtor && config.base_node.p2p.transport.is_tor() {
        let data_dir = if let Some(dir) = cli.libtor_data_dir.clone() {
            dir.join("libtor").join("base_node")
        } else {
            cli.common.get_base_path().join("libtor").join("base_node")
        };
        let tor = Tor::initialize(data_dir)?;
        tor.update_comms_transport(&mut config.base_node.p2p.transport)?;
        tor.run_background();
        debug!(
            target: LOG_TARGET,
            "Updated Tor comms transport: {:?}", config.base_node.p2p.transport
        );
    }

    // Run the base node
    runtime.block_on(run_base_node_with_cli(node_identity, Arc::new(config), cli, shutdown))?;

    Ok(())
}
