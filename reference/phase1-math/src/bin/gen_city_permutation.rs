//! Writes the frozen city permutation (Story 8.1) to `city_permutation.bin` in the crate root.
//!
//! ```
//! cargo run --release --bin gen_city_permutation
//! (cd reference/phase1-math && sha256sum -c city_permutation.bin.sha256)
//! ```
//! Regenerating must reproduce the committed file byte for byte.

use phase1_math::permutation::{derive_permutation, permutation_to_le_bytes};
use std::process::ExitCode;

const ROSTER: &[u8] = include_bytes!("../../../../Resources/city-zone-roster.csv");

fn main() -> ExitCode {
    let bytes = permutation_to_le_bytes(&derive_permutation(ROSTER));
    let path = concat!(env!("CARGO_MANIFEST_DIR"), "/city_permutation.bin");
    if let Err(e) = std::fs::write(path, &bytes) {
        eprintln!("could not write {path}: {e}");
        return ExitCode::FAILURE;
    }
    println!("wrote {path} ({} bytes)", bytes.len());
    println!("verify  : sha256sum -c city_permutation.bin.sha256");
    ExitCode::SUCCESS
}
