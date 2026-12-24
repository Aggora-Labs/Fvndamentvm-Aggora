// Copyright 2026. The AggoraCoin Project
//
// Story 26.4 (DW-2337): **the producer of the refuse-list's whole-table lines.** It derives the whole city table of the PUBLISHED practice master
// (`testnet/scripts/lib.sh`, `CITY_THROWAWAY_MASTER_RAW`) for TestNet and for MainNet, through the tool's own derivation, and prints one
// `<sha256>  <label>` line each for `Resources/throwaway-city-tables.sha256`. It reads no file, writes no file and makes no real key: the
// master is public. About 80 ms a city a core, so each network is about 38 minutes on one core.
//
//   cargo run --release --locked -p agc_node --example throwaway_city_table_hashes
use agc_node::city_ceremony::{check_rows, default_threads, derive_public_rows};
use phase1_math::CITY_COUNT;
use sha2::{Digest, Sha256};
use tari_common::configuration::Network;

/// Published, worthless: the known answers' master.
const PRACTICE_MASTER: &[u8; 32] = b"AGC-WORTHLESS-CITY-SEED-MASTER-1";

fn main() -> Result<(), String> {
    let count = u32::try_from(CITY_COUNT).map_err(|e| e.to_string())?;
    for (network, word) in [(Network::TestNet, "testnet"), (Network::MainNet, "mainnet")] {
        let progress = |done: u32, of: u32| eprintln!("{word}: derived {done} of {of} cities");
        let rows = derive_public_rows(network, PRACTICE_MASTER, 0, count, default_threads(), &progress)?;
        check_rows(0, &rows)?;
        let mut table = Sha256::new();
        rows.iter().for_each(|row| table.update(row));
        println!("{}  whole table: published practice master, {word}", hex::encode(table.finalize()));
    }
    Ok(())
}
