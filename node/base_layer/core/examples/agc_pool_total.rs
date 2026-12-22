// Copyright 2026. The AggoraCoin Project
//
// Story 16.4: **the legitimate note-pool total, from block files alone.** `agc_pool_total --network <localnet|testnet|mainnet> --blocks <dir>` reads
// `<dir>/<height:020>.agcblock` from height 1 upward (the files `agc_node` keeps in `<data_dir>/agc_blocks`), runs the chain checks (heights, links, body
// roots) and folds the blocks into `phase1_math::note_pool`'s total. It opens no database and no state, writes nothing and, unlike the node's own
// block store, never sweeps a stale `.tmp`. ⛔ It is an offline audit: no block path calls the function it wraps, and no validity rule rests on its output.
//
// Output (stdout, CSV): `height,generated,pool,in_tree`, one line per height. `pool` is every coinbase, Foundation note and release note less every
// payment's fee and `owed`; `in_tree` is `pool` less the coinbases not yet matured. ⚠️ A counterfeit inside the hidden pool changes no public number,
// so this total cannot see one (`docs/design.md` section 4.7).
//
// Exit codes: 0 done | 1 the files are not the chain (including a file that does not decode) or the totals underflow | 2 a height cannot be totalled (no
// height 1, kept only as a pruned record, missing, or a file or directory that cannot be read) | 64 usage (only localnet, testnet and mainnet are networks).
use std::{path::PathBuf, process::exit};

use tari_common::configuration::Network;
use tari_core::chain_storage::agc_state::audit::{note_pool_from_block_dir, AuditError, POOL_CSV_HEADER};

fn usage() -> ! {
    eprintln!("usage: agc_pool_total --network <localnet|testnet|mainnet> --blocks <dir>");
    exit(64)
}

fn main() {
    let args: Vec<String> = std::env::args().skip(1).collect();
    let (mut network, mut blocks): (Option<Network>, Option<PathBuf>) = (None, None);
    let mut i = 0;
    while i < args.len() {
        let Some(value) = args.get(i + 1) else { usage() };
        match args[i].as_str() {
            "--network" => {
                network = Some(match value.to_lowercase().as_str() {
                    "localnet" => Network::LocalNet,
                    "testnet" => Network::TestNet,
                    "mainnet" => Network::MainNet,
                    _ => usage(),
                })
            },
            "--blocks" => blocks = Some(PathBuf::from(value)),
            _ => usage(),
        }
        i += 2;
    }
    let (Some(network), Some(blocks)) = (network, blocks) else { usage() };
    match note_pool_from_block_dir(&blocks, network) {
        Ok(totals) => {
            println!("{POOL_CSV_HEADER}");
            for t in totals {
                println!("{}", t.csv_line());
            }
        },
        Err(e @ AuditError::BlockFile { .. }) => {
            eprintln!("refused: {e}");
            exit(2)
        },
        Err(e) => {
            eprintln!("refused: {e}");
            exit(1)
        },
    }
}
