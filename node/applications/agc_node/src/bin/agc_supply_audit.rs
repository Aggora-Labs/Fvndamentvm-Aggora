// Copyright 2026. The AggoraCoin Project
//
// Story 18.14 (D-828, EA-8): **`agc_supply_audit`, the supply audit from BLOCKS ALONE.** It recomputes the note-pool total, every city's counter and the
// Foundation's balance and outflow from a block directory, starting from a stated anchor, and prints them with the anchor. From the genesis it also runs
// the node's city rules over the blocks, so a city that mints more than it may is a named error. It never opens the database of
// the node it audits and writes nothing but the snapshot file you ask for.
//
//   agc_supply_audit --network N --blocks DIR [--anchor genesis | --anchor FILE --snapshot-sha256 HEX] [--write-snapshot FILE]
//
// `--anchor FILE` is a snapshot this tool wrote earlier (`--write-snapshot`); its sha256 must be named and is checked BEFORE a block is folded.
// The fold is `tari_core`'s `PoolFold`, the same one `agc_digest` uses. See `docs/security/supply-audit.md`.
//
// Exit codes (as `agc_digest`'s): 0 clean | 12 a named error | 64 usage.
use std::{path::PathBuf, process::ExitCode};

use clap::Parser;
use tari_common::configuration::Network;
use tari_core::chain_storage::agc_state::audit::{fold_block_dir, AnchorSnapshot, SupplyAudit};

/// Exit codes, the same numbers as `agc_digest`'s (this tool does not import that one: the digest's own files are guarded from it).
const EXIT_ERROR: u8 = 12;
const EXIT_USAGE: u8 = 64;

#[derive(Parser, Debug)]
#[clap(about = "The supply audit from blocks alone (Story 18.14, D-828). Read-only; it never reads a node's database.")]
struct Cli {
    /// The AGC network (localnet, testnet or mainnet).
    #[clap(long)]
    network: String,
    /// A block directory (`<data_dir>/agc_blocks`, or a copy of it), read-only.
    #[clap(long)]
    blocks: PathBuf,
    /// `genesis` (the default), or a snapshot file written by `--write-snapshot`.
    #[clap(long, default_value = "genesis")]
    anchor: String,
    /// The sha256 of the snapshot file, named by the operator (required with a snapshot anchor).
    #[clap(long)]
    snapshot_sha256: Option<String>,
    /// After folding, write the anchor of the tip to this file and print its sha256.
    #[clap(long)]
    write_snapshot: Option<PathBuf>,
}

fn network_of(text: &str) -> Result<Network, String> {
    match text.to_lowercase().as_str() {
        "localnet" => Ok(Network::LocalNet),
        "testnet" => Ok(Network::TestNet),
        "mainnet" => Ok(Network::MainNet),
        _ => Err(format!("--network {text:?}: the networks are localnet, testnet and mainnet")),
    }
}

fn main() -> ExitCode {
    let cli = match Cli::try_parse() {
        Ok(c) => c,
        Err(e) => {
            let code = if e.use_stderr() { EXIT_USAGE } else { 0 };
            let _ = e.print();
            return ExitCode::from(code);
        },
    };
    let usage = |why: String| {
        eprintln!("usage: {why}");
        ExitCode::from(EXIT_USAGE)
    };
    let refused = |why: String| {
        eprintln!("refused: {why}");
        ExitCode::from(EXIT_ERROR)
    };
    let network = match network_of(&cli.network) {
        Ok(n) => n,
        Err(e) => return usage(e),
    };
    let mut audit = if cli.anchor == "genesis" {
        if cli.snapshot_sha256.is_some() {
            return usage("--snapshot-sha256 goes with a snapshot anchor, not with --anchor genesis".into());
        }
        let mut audit = SupplyAudit::from_genesis(network);
        // Only from the genesis: a snapshot does not hold the city rows.
        if let Err(e) = audit.check_city_mints() {
            return refused(e.to_string());
        }
        audit
    } else {
        let Some(sha) = &cli.snapshot_sha256 else {
            return usage("a snapshot anchor needs --snapshot-sha256 <hex>: the hash is the operator's, never read from the file".into());
        };
        let text = match std::fs::read_to_string(&cli.anchor) {
            Ok(t) => t,
            Err(e) => return refused(format!("cannot read the snapshot {}: {e}", cli.anchor)),
        };
        // The hash is checked first: a wrong hash is refused before one block is folded.
        let anchor = match AnchorSnapshot::parse_verified(&text, sha, network) {
            Ok(a) => a,
            Err(e) => return refused(e.to_string()),
        };
        match SupplyAudit::from_anchor(&anchor, &sha.trim().to_lowercase()) {
            Ok(a) => a,
            Err(e) => return refused(e.to_string()),
        }
    };
    if let Some(path) = &cli.write_snapshot {
        // Never overwrite the anchor this run was started from (a same-file path through a link or `./` counts).
        if cli.anchor != "genesis" {
            let same = match (std::fs::canonicalize(path), std::fs::canonicalize(&cli.anchor)) {
                (Ok(a), Ok(b)) => a == b,
                _ => path.as_os_str() == std::ffi::OsStr::new(&cli.anchor),
            };
            if same {
                return usage("--write-snapshot names the --anchor file: a snapshot never overwrites its own anchor".into());
            }
        }
    }
    if let Err(e) = fold_block_dir(&mut audit, &cli.blocks) {
        return refused(e.to_string());
    }
    let report = match audit.report() {
        Ok(r) => r,
        Err(e) => return refused(e.to_string()),
    };
    // The snapshot is written BEFORE anything is printed, so a failed write never leaves a clean-looking report on stdout.
    let mut snapshot_sha = None;
    if let Some(path) = &cli.write_snapshot {
        let text = audit.anchor_snapshot().to_text();
        // Atomic: a temporary file beside the target, synced, then renamed over it, so a stop leaves the old file or the whole new one.
        let tmp = path.with_extension("tmp-write");
        let written = std::fs::File::create(&tmp).and_then(|mut f| {
            use std::io::Write as _;
            f.write_all(text.as_bytes())?;
            f.sync_all()
        });
        if let Err(e) = written.and_then(|()| std::fs::rename(&tmp, path)) {
            let _ = std::fs::remove_file(&tmp);
            return refused(format!("cannot write {}: {e}", path.display()));
        }
        snapshot_sha = Some(AnchorSnapshot::sha256_hex(&text));
    }
    print!("{}", report.render());
    if let Some(sha) = snapshot_sha {
        println!("snapshot_sha256 {sha}");
    }
    ExitCode::SUCCESS
}
