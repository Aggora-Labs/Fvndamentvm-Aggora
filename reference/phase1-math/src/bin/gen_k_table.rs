//! Writes the frozen `k` table (D-6) to `k_table.bin` in the crate root.
//!
//! ```
//! cargo run --release --bin gen_k_table
//! sha256sum -c k_table.bin.sha256
//! ```
//!
//! Regenerating must reproduce the committed file byte for byte; the test
//! `the_frozen_file_is_the_rule_at_every_entry` checks it against the stepwise rule.

use phase1_math::KTable;
use std::process::ExitCode;

fn main() -> ExitCode {
    let t = KTable::frozen();
    let bytes = t.to_le_bytes();
    let path = concat!(env!("CARGO_MANIFEST_DIR"), "/k_table.bin");
    if let Err(e) = std::fs::write(path, &bytes) {
        eprintln!("could not write {path}: {e}");
        return ExitCode::FAILURE;
    }
    println!("wrote {path}");
    println!("entries : {} (n = 0..={})", t.len(), t.len() - 1);
    println!("bytes   : {}", bytes.len());
    println!("verify  : sha256sum -c k_table.bin.sha256");
    ExitCode::SUCCESS
}
