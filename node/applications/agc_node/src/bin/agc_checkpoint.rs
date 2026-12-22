// Copyright 2026. The AggoraCoin Project
//
// Story 12.30 (D-231): **`agc_checkpoint`, the founder checkpoint tool.** Three subcommands:
//
//   sign    --network N --height H --hash <64 hex> (--key-file FILE [--passphrase-fd N] | --localnet-key) [--out FILE] [--no-policy-check]
//           Signs "block <hash> at height <H> is canonical" with a founder key (BOTH halves, Story 23.5) and prints the checkpoint's wire form as ONE
//           line of hex (stdout; anything else goes to stderr). The digest is the node's own `checkpoint_digest`, never a second one.
//   verify  --network N <hex | @file>
//           Reads a checkpoint back and says whether network N's founder key set accepts its signatures. Consults no chain.
//   submit  --grpc ADDR <hex | @file>
//           Offers a checkpoint to a running node's `SubmitAgcCheckpoint` (the node must list `submit_agc_checkpoint` in
//           `grpc_server_allow_methods`). The node's console command `submit-checkpoint <hex>` does the same without gRPC.
//
// A checkpoint only chooses between branches: it can pin a node to a chain it already follows, never move a coin (I-8). The key is read from a
// file and never written anywhere. Story 23.6: the key file is a version-2 sealed store (`agc_sign keygen`), or on LocalNet alone the clear hybrid form (160
// hex characters). MainNet's and TestNet's own founder keys have a placeholder SLH-DSA half until Story 23.8. `--localnet-key` exists only in a build with the `localnet-checkpoint-signer` feature (a PUBLISHED, worthless
// key, LocalNet alone); a release build has no such option and carries no such seed.
use std::{path::PathBuf, process::ExitCode};

use agc_node::{
    authority_sign::read_founder_key,
    checkpoint_tool::{describe_wire, sign_to_wire},
};
use clap::{Parser, Subcommand};
use minotari_app_grpc::tari_rpc::{self, base_node_client::BaseNodeClient};
use tari_common::configuration::Network;

#[derive(Parser, Debug)]
#[clap(about = "Sign, check and submit a founder checkpoint (Story 12.30, D-231)")]
struct Cli {
    #[clap(subcommand)]
    command: Command,
}

#[derive(Subcommand, Debug)]
enum Command {
    /// Sign a checkpoint and print its wire form as hex.
    Sign {
        /// The AGC network the checkpoint is for (localnet, testnet or mainnet): the signature is bound to it and to its genesis block.
        #[clap(long)]
        network: String,
        /// The height of the block being declared canonical.
        #[clap(long)]
        height: u64,
        /// That block's hash, 64 hex characters.
        #[clap(long)]
        hash: String,
        /// The founder key: a sealed hybrid store (`agc_sign keygen`); on LocalNet alone also a file of 160 hex characters (the Ed25519 seed, then the 48
        /// bytes of SLH-DSA key generation material).
        #[cfg_attr(feature = "localnet-checkpoint-signer", clap(conflicts_with = "localnet_key"))]
        #[clap(long)]
        key_file: Option<PathBuf>,
        /// Read the store's passphrase from this descriptor: a pipe. Without it the terminal asks, with no echo.
        #[clap(long)]
        passphrase_fd: Option<u32>,
        /// Sign with LocalNet's PUBLISHED, worthless key. Present only in a build with the `localnet-checkpoint-signer` feature; LocalNet alone.
        #[cfg(feature = "localnet-checkpoint-signer")]
        #[clap(long)]
        localnet_key: bool,
        /// Also write the hex to this file.
        #[clap(long)]
        out: Option<PathBuf>,
        /// Do not check the key against the network's founder key set (to sign one part of an m-of-n checkpoint, or for a set this build lacks).
        #[clap(long)]
        no_policy_check: bool,
    },
    /// Read a checkpoint and check its signatures against a network's founder key set.
    Verify {
        #[clap(long)]
        network: String,
        /// The checkpoint as hex, or `@path` to read it from a file.
        checkpoint: String,
    },
    /// Offer a checkpoint to a running node.
    Submit {
        /// The node's gRPC address, e.g. http://127.0.0.1:18142
        #[clap(long)]
        grpc: String,
        /// The checkpoint as hex, or `@path` to read it from a file.
        checkpoint: String,
    },
}

fn network_of(text: &str) -> Result<Network, String> {
    text.parse().map_err(|e| format!("--network {text:?}: {e:?}"))
}

/// Hex given on the command line, or `@path` naming a file that holds it (whitespace ignored).
fn checkpoint_bytes(arg: &str) -> Result<Vec<u8>, String> {
    let text = match arg.strip_prefix('@') {
        Some(path) => std::fs::read_to_string(path).map_err(|e| format!("{path}: {e}"))?,
        None => arg.to_string(),
    };
    let compact: String = text.split_whitespace().collect();
    hex::decode(&compact).map_err(|e| format!("the checkpoint is not hex: {e}"))
}

fn run(cli: Cli) -> Result<(), String> {
    match cli.command {
        Command::Sign {
            network,
            height,
            hash,
            key_file,
            passphrase_fd,
            #[cfg(feature = "localnet-checkpoint-signer")]
            localnet_key,
            out,
            no_policy_check,
        } => {
            let network = network_of(&network)?;
            let hash: [u8; 32] = hex::decode(&hash)
                .map_err(|e| format!("--hash: not hex ({e})"))?
                .try_into()
                .map_err(|v: Vec<u8>| format!("--hash: {} bytes, want 32 (64 hex characters)", v.len()))?;
            #[cfg(feature = "localnet-checkpoint-signer")]
            if localnet_key {
                if network != Network::LocalNet {
                    return Err(format!("--localnet-key signs for LocalNet alone, and the network is {network:?}"));
                }
                if passphrase_fd.is_some() {
                    return Err("--passphrase-fd does not apply to --localnet-key: no store is opened".to_string());
                }
                let wire = tari_core::consensus::localnet_checkpoint_signer::sign(height, &tari_common_types::types::FixedHash::from(hash))
                    .to_wire()
                    .map_err(|e| e.to_string())?;
                return emit(&wire, out.as_deref());
            }
            let key_file = key_file.ok_or("name a founder key with --key-file")?;
            // The output is judged BEFORE the key is read: a command that would write over a key or a store does not open the key.
            if let Some(out) = &out {
                agc_node::authority_sign::refuse_to_overwrite_key(out, &key_file)?;
                agc_node::authority_sign::refuse_to_overwrite_store(out)?;
            }
            let key = read_founder_key(network, &key_file, passphrase_fd)?;
            let wire = sign_to_wire(network, height, hash, &key, !no_policy_check)?;
            emit(&wire, out.as_deref())
        },
        Command::Verify { network, checkpoint } => {
            let line = describe_wire(network_of(&network)?, &checkpoint_bytes(&checkpoint)?)?;
            println!("{line}");
            if line.contains("REFUSES it") {
                return Err("the founder key set refuses this checkpoint".to_string());
            }
            Ok(())
        },
        Command::Submit { grpc, checkpoint } => {
            let wire = checkpoint_bytes(&checkpoint)?;
            let uri = if grpc.contains("://") { grpc.clone() } else { format!("http://{grpc}") };
            let rt = tokio::runtime::Builder::new_current_thread().enable_all().build().map_err(|e| e.to_string())?;
            let answer = rt.block_on(async {
                let mut client = BaseNodeClient::connect(uri.clone()).await.map_err(|e| format!("cannot reach {uri}: {e}"))?;
                Ok::<_, String>(client.submit_agc_checkpoint(tari_rpc::SubmitAgcCheckpointRequest { checkpoint: wire }).await)
            })?;
            match answer {
                Ok(r) => {
                    let r = r.into_inner();
                    let state = tari_rpc::AgcCheckpointState::try_from(r.state).map(|s| s.as_str_name()).unwrap_or("UNKNOWN");
                    println!("{state}; persisted: {}", r.persisted);
                    if r.state == tari_rpc::AgcCheckpointState::AgcCheckpointUnspecified as i32 || state == "UNKNOWN" {
                        return Err("the node's answer carried no known state: do not assume the checkpoint was accepted".to_string());
                    }
                    if !r.persist_error.is_empty() {
                        return Err(format!("the node holds the checkpoint in memory only: its file could not be written ({})", r.persist_error));
                    }
                    Ok(())
                },
                Err(status) => Err(format!("{:?}: {}", status.code(), status.message())),
            }
        },
    }
}

/// The hex goes to stdout as one line (so it pipes into `submit`), and to `out` if asked.
fn emit(wire: &[u8], out: Option<&std::path::Path>) -> Result<(), String> {
    let hex = hex::encode(wire);
    if let Some(path) = out {
        agc_node::authority_sign::refuse_to_overwrite_store(path)?;
        std::fs::write(path, format!("{hex}\n")).map_err(|e| format!("{}: {e}", path.display()))?;
        eprintln!("wrote {} bytes ({} hex characters) to {}", wire.len(), hex.len(), path.display());
    }
    println!("{hex}");
    Ok(())
}

fn main() -> ExitCode {
    match run(Cli::parse()) {
        Ok(()) => ExitCode::SUCCESS,
        Err(e) => {
            eprintln!("agc_checkpoint: {e}");
            ExitCode::FAILURE
        },
    }
}
