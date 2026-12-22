// Copyright 2026. The AggoraCoin Project
//
// Story 2.8a: the verifier workload `node/scripts/bench_verify.sh` runs when it is given no `--cmd`. It ASSERTS NO FIGURE:
// it counts, and `bench_verify.sh` (which owns the clock, the idle assertion and the TAINTED guard) divides.
//
//   agc_verify_load --prepare TX_FILE
//       takes ONE honest payment from the committed corpus (`plonk-verifier/corpus/payments.txt`, `valid_at_floor`: a REAL pair-key
//       payment (751 B or 1,551 B, Story 24.7a) made through the wallet's pinned prover; Story 14.8 retired proving from this tool), checks the node accepts it,
//       and writes its canonical wire bytes to TX_FILE. Not timed.
//
//   agc_verify_load --run TX_FILE --seconds S
//       starts BENCH_VERIFY_PROCS (default 1) workers, each with its OWN `PaymentValidator` (the verifier is in-process: one thread
//       a worker, no child), and has each call the node's real `PaymentValidator::validate` on that transaction until S seconds
//       have passed. `validate` is a pure check
//       (it inserts no nullifier), so every call does the node's full per-payment work: the cheap checks, the proof
//       decode, both ciphertext digests and the SNARK verification. Prints `payments_verified=N`.
//
// A rejection during `--run` is a defect, never a slow payment: the run exits 1 and `bench_verify.sh` reports no figure.
// Setup (parsing the pinned key, loading the `k` table) falls inside `bench_verify.sh`'s wall clock, so it can only LOWER a
// figure, never raise it.
//
// Exit codes: 0 done | 1 a rejection or a failed setup | 64 usage.
use std::{
    process::exit,
    time::{Duration, Instant},
};

use tari_core::{
    chain_storage::{
        nullifiers::NullifierSet,
        roots::{RootWindow, ROOT_WINDOW_LEN},
    },
    validation::payment::{PaymentTransaction, PaymentValidator},
};

/// Above D-25's floor for this transaction's wire size, so the fee floor never decides a run (as `known_attacks.rs`).
const FEE: u64 = 1_000_000;

fn usage() -> ! {
    eprintln!(
        "usage: agc_verify_load --prepare TX_FILE\n       agc_verify_load --run TX_FILE --seconds S   (workers: \
         BENCH_VERIFY_PROCS, default 1)"
    );
    exit(64)
}

fn die(msg: String) -> ! {
    eprintln!("agc_verify_load: {msg}");
    exit(1)
}

/// The chain position a payment of `tx`'s epoch is validated at, with its root the newest in the window and an empty
/// nullifier set: `tests/known_attacks.rs`'s `world`, so the workload validates exactly what the suite accepts.
fn world(tx: &PaymentTransaction) -> (u64, RootWindow, NullifierSet) {
    let height = u64::from(tx.epoch) * phase1_math::BLOCKS_PER_EPOCH;
    if height <= ROOT_WINDOW_LEN {
        die(format!("the transaction's epoch {} is too early to build a full root window", tx.epoch));
    }
    let tip = height - 1;
    let mut roots = RootWindow::in_memory();
    for h in (tip - ROOT_WINDOW_LEN)..=tip {
        let root = if h == tip {
            tx.root
        } else {
            let mut f = [0xEEu8; 32];
            f[24..].copy_from_slice(&h.to_be_bytes());
            f
        };
        roots.push(h, root).unwrap_or_else(|e| die(format!("building the root window: {e}")));
    }
    (height, roots, NullifierSet::in_memory())
}

/// The committed corpus of real payments (public data).
const CORPUS: &str = include_str!("../../../../plonk-verifier/corpus/payments.txt");

fn prepare(out: &str) {
    let line = CORPUS.lines().find(|l| l.starts_with("payment valid_at_floor ")).unwrap_or_else(|| die("the corpus has no `valid_at_floor` payment".into()));
    let hex = line.split(' ').nth(2).unwrap_or_else(|| die("a malformed corpus line".into()));
    let wire: Vec<u8> = (0..hex.len() / 2).map(|i| u8::from_str_radix(&hex[2 * i..2 * i + 2], 16).unwrap_or_else(|e| die(format!("corpus hex: {e}")))).collect();
    let tx = PaymentTransaction::from_wire_bytes(&wire).unwrap_or_else(|e| die(format!("the corpus payment does not decode: {e:?}")));
    let (height, roots, nulls) = world(&tx);
    let mut v = PaymentValidator::new().unwrap_or_else(|e| die(format!("starting the validator: {e:?}")));
    v.validate(&tx, height, &roots, &nulls)
        .unwrap_or_else(|e| die(format!("the node rejects the honest payment: {e:?}")));
    let bytes = tx.to_wire_bytes().unwrap_or_else(|e| die(format!("encoding: {e:?}")));
    std::fs::write(out, &bytes).unwrap_or_else(|e| die(format!("cannot write {out}: {e}")));
    println!("prepared {out}: one honest payment, {} bytes on the wire, accepted by the node", bytes.len());
}

fn run(tx_file: &str, seconds: u64) {
    let bytes = std::fs::read(tx_file).unwrap_or_else(|e| die(format!("cannot read {tx_file}: {e}")));
    let tx = PaymentTransaction::from_wire_bytes(&bytes).unwrap_or_else(|e| die(format!("{tx_file}: {e:?}")));
    let procs: usize = match std::env::var("BENCH_VERIFY_PROCS") {
        Ok(p) => p.parse().ok().filter(|&n| n >= 1).unwrap_or_else(|| die(format!("BENCH_VERIFY_PROCS={p} is not an integer >= 1"))),
        Err(std::env::VarError::NotPresent) => 1,
        Err(e) => die(format!("BENCH_VERIFY_PROCS: {e}")),
    };
    let Some(deadline) = Instant::now().checked_add(Duration::from_secs(seconds)) else { usage() };
    let counts: Vec<u64> = std::thread::scope(|sc| {
        let workers: Vec<_> = (0..procs)
            .map(|w| {
                let tx = tx.clone();
                sc.spawn(move || {
                    let mut v = PaymentValidator::new().unwrap_or_else(|e| die(format!("worker {w}: starting the validator: {e:?}")));
                    let (height, roots, nulls) = world(&tx);
                    let mut n = 0u64;
                    while Instant::now() < deadline {
                        if let Err(e) = v.validate(&tx, height, &roots, &nulls) {
                            die(format!("worker {w}: the node rejected the honest payment after {n} acceptances: {e:?}"));
                        }
                        n += 1;
                    }
                    n
                })
            })
            .collect();
        workers.into_iter().map(|h| h.join().unwrap_or_else(|_| die("a worker panicked".into()))).collect()
    });
    println!("workers={procs} per_worker={counts:?}");
    println!("payments_verified={}", counts.iter().sum::<u64>());
}

fn main() {
    let args: Vec<String> = std::env::args().skip(1).collect();
    match args.iter().map(String::as_str).collect::<Vec<_>>().as_slice() {
        ["--prepare", out] => prepare(out),
        ["--run", tx, "--seconds", s] => match s.parse::<u64>() {
            Ok(secs) if secs >= 1 => run(tx, secs),
            _ => usage(),
        },
        _ => usage(),
    }
}
