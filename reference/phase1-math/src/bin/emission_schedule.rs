//! Prints the block reward of blocks `1..=N`, one per line, in atomic units, by `block_reward` (D-10, D-11,
//! `docs/economy.md` §2). Block 1 is the first block after genesis and is minted with `generated = 0`.
//!
//! ```
//! cargo run --release --bin emission_schedule -- 100
//! ```
//!
//! The Story 4.1 private-network harness (`testnet/scripts/agcnet.py`) checks what the nodes minted against this output. It
//! must not keep a copy of the rule (NFR4): this crate is the one copy.

use phase1_math::block_reward;
use std::io::{BufWriter, Write};
use std::process::ExitCode;

fn main() -> ExitCode {
    let n: u64 = match std::env::args().nth(1).as_deref().map(str::parse) {
        Some(Ok(n)) => n,
        _ => {
            eprintln!("usage: emission_schedule <number of blocks after genesis>");
            return ExitCode::FAILURE;
        }
    };
    let mut out = BufWriter::new(std::io::stdout().lock());
    let mut generated: u128 = 0;
    for _ in 0..n {
        let r = block_reward(generated);
        if writeln!(out, "{r}").is_err() {
            return ExitCode::FAILURE;
        }
        generated += r;
    }
    if out.flush().is_err() {
        return ExitCode::FAILURE;
    }
    ExitCode::SUCCESS
}
