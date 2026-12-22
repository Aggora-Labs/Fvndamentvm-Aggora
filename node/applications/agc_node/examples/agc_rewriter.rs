// Copyright 2026. The AggoraCoin Project
//
// Story 21.14 (D-835): **the rewriter on the wire**, the command line of `agc_node::rewriter`. A TEST TOOL for LocalNet, never shipped: it is built only
// with `--features localnet-lying-node`.
//
//   agc_rewriter --route LISTEN=NODE [--route LISTEN=NODE] [--lie NAME[,NAME...]]      (or AGC_REWRITE=NAME[,NAME...])
//
// Point the wallet at LISTEN. The lies are Story 21.13's: omit-output, change-note-key, wrong-epoch, fabricate-evidence, refuse-and-relay, freeze-tip,
// other-block-hashes, and Story 21.31's checkpoint-other-block, checkpoint-bad-signature, checkpoint-over-long, drop-checkpoint. With none armed every call is relayed as it is. Every address must be loopback, RFC 1918 or RFC 5737. Plaintext only.
use std::{process::ExitCode, sync::Arc};

use agc_node::rewriter::{bind, parse_rewrite, Rewriter, REWRITE_ENV};
use clap::Parser;

#[derive(Parser, Debug)]
#[clap(about = "A plaintext intermediary between agc-wallet and one or two LocalNet nodes that can bend answers (test tool, Story 21.14)")]
struct Args {
    /// LISTEN=NODE, e.g. 127.0.0.1:29001=127.0.0.1:28201. Give it twice for two nodes.
    #[clap(long, required = true)]
    route: Vec<String>,
    /// The lies to arm, comma-separated. Without this, the value of AGC_REWRITE.
    #[clap(long)]
    lie: Option<String>,
}

#[tokio::main]
async fn main() -> ExitCode {
    match run(Args::parse()).await {
        Ok(()) => ExitCode::SUCCESS,
        Err(e) => {
            eprintln!("agc_rewriter: {e}");
            ExitCode::FAILURE
        },
    }
}

async fn run(args: Args) -> Result<(), String> {
    let env = std::env::var_os(REWRITE_ENV)
        .map(|v| v.into_string().map_err(|v| format!("{REWRITE_ENV}={v:?} is not UTF-8")))
        .transpose()?;
    let rewriter = Arc::new(Rewriter::new(parse_rewrite(args.lie.as_deref().or(env.as_deref()))?));
    let bound = bind(&args.route).await?;
    let mut serving = tokio::task::JoinSet::new();
    for (listener, node) in bound {
        let listen = listener.local_addr().map_err(|e| e.to_string())?;
        eprintln!("agc_rewriter: listening on {listen} for {node}");
        serving.spawn(rewriter.clone().serve(listener, node));
    }
    eprintln!("agc_rewriter: armed [{}]", rewriter.armed().collect::<Vec<_>>().join(", "));
    match serving.join_next().await {
        Some(ended) => ended.map_err(|e| e.to_string())?.map_err(|e| e.to_string()),
        None => Ok(()),
    }
}
