// Copyright 2026. The AggoraCoin Project
//
// Story 16.29 (D-823), T1: the COLD cost of one RandomX light-mode verify, committed so the time-budget relations
// (`agc_node/src/time_budgets.rs`) have a figure to be tied to. Not consensus. See `bench/randomx_verify/README.md`.
//
//   randomx_verify_bench [--n N] [--builds B]
//
// For each of two profiles (the recommended flags WITH JIT, and `FLAG_DEFAULT` WITHOUT JIT, the slowest supported profile) it builds a FRESH
// `RandomXFactory` (nothing cached), builds B VMs on distinct keys (cache init + VM), then hashes N DISTINCT inputs on one VM (a distinct input
// every time, so no header cache can answer). It prints one machine-readable line a profile:
//   RX profile=<jit|nojit> flags=<..> n=<N> builds=<B> build_median_us=.. build_p99_us=.. hash_median_us=.. hash_p99_us=.. hash_max_us=..
use std::{process::exit, time::Instant};

use randomx_rs::RandomXFlag;
use tari_core::proof_of_work::randomx_factory::RandomXFactory;

fn pct(sorted: &[u128], p: f64) -> u128 {
    let idx = (((sorted.len() as f64) * p).ceil() as usize).clamp(1, sorted.len()) - 1;
    sorted[idx]
}

fn run(profile: &str, flags: RandomXFlag, n: usize, builds: usize) {
    let factory = RandomXFactory::new_with_flags(builds + 1, flags);
    let mut build_us = Vec::new();
    let mut vm = None;
    for b in 0..builds {
        let key = format!("agc-16-29-bench-seed-{profile}-{b}");
        let t = Instant::now();
        let v = factory.create(key.as_bytes(), None, None).expect("vm build");
        build_us.push(t.elapsed().as_micros());
        vm = Some(v);
    }
    let vm = vm.expect("at least one build");
    let mut hash_us = Vec::with_capacity(n);
    for i in 0..n {
        // a header-sized blob (76 B hashing blob), distinct every time
        let mut blob = [0u8; 76];
        blob[..8].copy_from_slice(&(i as u64).to_le_bytes());
        blob[8..16].copy_from_slice(&0x9e37_79b9_7f4a_7c15u64.wrapping_mul(i as u64 + 1).to_le_bytes());
        let t = Instant::now();
        let h = vm.calculate_hash(&blob).expect("hash");
        hash_us.push(t.elapsed().as_micros());
        assert_eq!(h.len(), 32);
    }
    build_us.sort_unstable();
    hash_us.sort_unstable();
    println!(
        "RX profile={profile} flags={flags:?} n={n} builds={builds} build_median_us={} build_p99_us={} hash_median_us={} hash_p99_us={} hash_max_us={}",
        pct(&build_us, 0.5),
        pct(&build_us, 0.99),
        pct(&hash_us, 0.5),
        pct(&hash_us, 0.99),
        hash_us[hash_us.len() - 1]
    );
}

fn main() {
    let mut n = 200usize;
    let mut builds = 5usize;
    let mut args = std::env::args().skip(1);
    while let Some(a) = args.next() {
        match a.as_str() {
            "--n" => n = args.next().and_then(|v| v.parse().ok()).unwrap_or_else(|| usage()),
            "--builds" => builds = args.next().and_then(|v| v.parse().ok()).unwrap_or_else(|| usage()),
            _ => usage(),
        }
    }
    if n < 200 || builds < 1 {
        eprintln!("n must be at least 200 and builds at least 1");
        exit(64);
    }
    run("jit", RandomXFlag::get_recommended_flags(), n, builds);
    run("nojit", RandomXFlag::FLAG_DEFAULT, n, builds);
}

fn usage() -> ! {
    eprintln!("usage: randomx_verify_bench [--n N (>=200)] [--builds B]");
    exit(64)
}
