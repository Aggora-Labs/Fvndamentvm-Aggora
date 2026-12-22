// Copyright 2026. The AggoraCoin Project
//
// Story 16.26 (D-817): **`agc_digest`, the weekly chain-health record any operator can run.** Two subcommands:
//
//   run   --network N (--blocks DIR | --grpc ADDR) [--second-blocks DIR | --second-grpc ADDR] --out DIR [--max-blocks N] [--allow-remote]
//         Reads whole blocks from the operator's own node and, when one is named, from a second node of the operator's choosing; builds one row per
//         UTC day; appends the closed days to `<out>/digest-history.csv`; says so once, in a message, when the short median passes twice the long
//         one or more than half a short window's blocks are above the effective median.
//   week  --out DIR
//         Prints the last seven rows as a table, each column with its unit.
//
// It is READ-ONLY: it reads two read routes of a node (`get_agc_block_range`, `get_agc_chain_health`; each must be named in the node's
// `grpc_server_allow_methods`) or a block directory, and writes only into `--out`. It holds no key, takes no action, and nothing it writes is read by
// a node. A plain connection to a machine that is not this one needs `--allow-remote`.
//
// Run it once a day (a node that prunes keeps no whole block below its floor, so a run must come at least as often as that window; a counter is a
// sample, so a day it did not run says `not sampled`).
//
// Exit codes: 0 clean | 10 a notice was given | 11 the two nodes disagree | 12 a named error | 64 usage.
use std::{path::PathBuf, process::ExitCode};

use agc_node::digest::{
    run,
    week,
    BlockSource,
    DirSource,
    GrpcSource,
    RunConfig,
    DEFAULT_MAX_BLOCKS,
    EXIT_ERROR,
    EXIT_USAGE,
};
use clap::{Parser, Subcommand};
use tari_common::configuration::Network;

#[derive(Parser, Debug)]
#[clap(about = "The weekly chain-health record (Story 16.26, D-817). It measures what the chain costs a node; it is read-only.")]
struct Cli {
    #[clap(subcommand)]
    command: Command,
}

#[derive(Subcommand, Debug)]
enum Command {
    /// Read the node (and a second node), append the closed days to the history, and say so once if the figures are unusual.
    Run {
        /// The AGC network (localnet, testnet or mainnet).
        #[clap(long)]
        network: String,
        /// Your node's block directory (`<data_dir>/agc_blocks`), read-only.
        #[clap(long, conflicts_with = "grpc")]
        blocks: Option<PathBuf>,
        /// Your node's gRPC address; it must list `get_agc_block_range` and `get_agc_chain_health` in `grpc_server_allow_methods`.
        #[clap(long)]
        grpc: Option<String>,
        /// A second node's block directory.
        #[clap(long, conflicts_with = "second_grpc")]
        second_blocks: Option<PathBuf>,
        /// A second node's gRPC address (a node of your own choosing: without one every row says NOT CROSS-CHECKED).
        #[clap(long)]
        second_grpc: Option<String>,
        /// The directory the history, the state and the notices are written into (the only place this tool writes).
        #[clap(long)]
        out: PathBuf,
        /// The most blocks read from one node in one run.
        #[clap(long, default_value_t = DEFAULT_MAX_BLOCKS, value_parser = clap::value_parser!(u64).range(1..))]
        max_blocks: u64,
        /// Allow a plain connection to an address that is not loopback (D-803: a reader trusts its own node; this is the explicit step past it).
        #[clap(long)]
        allow_remote: bool,
    },
    /// Print the last seven rows of the history.
    Week {
        #[clap(long)]
        out: PathBuf,
    },
}

fn network_of(text: &str) -> Result<Network, String> {
    match text.to_lowercase().as_str() {
        "localnet" => Ok(Network::LocalNet),
        "testnet" => Ok(Network::TestNet),
        "mainnet" => Ok(Network::MainNet),
        _ => Err(format!("--network {text:?}: the networks are localnet, testnet and mainnet")),
    }
}

fn open_source(blocks: &Option<PathBuf>, grpc: &Option<String>, network: Network, allow_remote: bool) -> Result<Option<Box<dyn BlockSource>>, String> {
    match (blocks, grpc) {
        (Some(dir), _) => Ok(Some(Box::new(DirSource::open(dir, network)?))),
        (None, Some(addr)) => Ok(Some(Box::new(GrpcSource::connect(addr, allow_remote)?))),
        (None, None) => Ok(None),
    }
}

fn main() -> ExitCode {
    // A usage error is exit 64 (clap's own default is 2); `--help` and `--version` still exit 0.
    let cli = match Cli::try_parse() {
        Ok(c) => c,
        Err(e) => {
            let code = if e.use_stderr() { EXIT_USAGE } else { 0 };
            let _ = e.print();
            return ExitCode::from(code);
        },
    };
    match cli.command {
        Command::Week { out } => match week(&out) {
            Ok(text) => {
                print!("{text}");
                ExitCode::SUCCESS
            },
            Err(e) => {
                eprintln!("refused: {e}");
                ExitCode::from(EXIT_ERROR)
            },
        },
        Command::Run { network, blocks, grpc, second_blocks, second_grpc, out, max_blocks, allow_remote } => {
            let usage = |why: String| {
                eprintln!("usage: {why}");
                ExitCode::from(EXIT_USAGE)
            };
            let network = match network_of(&network) {
                Ok(n) => n,
                Err(e) => return usage(e),
            };
            // The addresses are checked before any connection (a non-loopback address without --allow-remote is refused here).
            let first = match open_source(&blocks, &grpc, network, allow_remote) {
                Ok(Some(s)) => s,
                Ok(None) => return usage("name your node with --blocks DIR or --grpc ADDR".to_string()),
                Err(e) => return usage(e),
            };
            let mut first = first;
            // A second node that cannot be reached does not stop the run: it is single-node, and says why once.
            let mut second_error = None;
            let mut second = match open_source(&second_blocks, &second_grpc, network, allow_remote) {
                Ok(s) => s,
                Err(e) if e.contains("--allow-remote") => return usage(e),
                Err(e) => {
                    second_error = Some(e);
                    None
                },
            };
            if let Some(e) = &second_error {
                eprintln!("the second node could not be opened: {e}");
            }
            let now = std::time::SystemTime::now().duration_since(std::time::UNIX_EPOCH).map_or(0, |d| d.as_secs());
            let cfg = RunConfig { network, out, max_blocks, now };
            let second_ref: Option<&mut dyn BlockSource> = match second.as_mut() {
                Some(b) => Some(&mut **b),
                None => None,
            };
            match run(&cfg, first.as_mut(), second_ref) {
                Ok(report) => {
                    for line in &report.lines {
                        println!("{line}");
                    }
                    println!("{}", agc_node::digest::DISCLAIMER);
                    ExitCode::from(report.exit)
                },
                Err(e) => {
                    eprintln!("refused: {e}");
                    ExitCode::from(EXIT_ERROR)
                },
            }
        },
    }
}
