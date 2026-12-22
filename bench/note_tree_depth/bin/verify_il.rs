//! Jawad scratch: interleaved verify timing through the node's API (barretenberg-rs PipeBackend, one thread).
//! Usage: verify_il <rounds> <batch> <work dir>...   (each dir has vk_out/vk, il/proof, il/public_inputs)
use agc_payment_harness::bbapi::{words, Verifier};
use std::time::Instant;
use vbench::codec;

fn main() {
    let a: Vec<String> = std::env::args().collect();
    let rounds: usize = a[1].parse().unwrap();
    let batch: usize = a[2].parse().unwrap();
    let dirs = &a[3..];
    let mut ver = Verifier::new();
    let load: Vec<(Vec<u8>, Vec<[u8; 32]>, Vec<u8>, Vec<u8>, usize)> = dirs
        .iter()
        .map(|d| {
            let vk = std::fs::read(format!("{d}/vk_out/vk")).unwrap();
            let pi = words(&std::fs::read(format!("{d}/il/public_inputs")).unwrap());
            let pf = std::fs::read(format!("{d}/il/proof")).unwrap();
            let log_n = u64::from_be_bytes(vk[24..32].try_into().unwrap()) as usize;
            let comp = codec::compress(&pf, log_n).unwrap();
            (vk, pi, pf, comp, log_n)
        })
        .collect();
    let mut v: Vec<Vec<f64>> = vec![vec![]; dirs.len()];
    let mut dv: Vec<Vec<f64>> = vec![vec![]; dirs.len()];
    for _ in 0..rounds {
        for (i, (vk, pi, pf, comp, log_n)) in load.iter().enumerate() {
            let t = Instant::now();
            for _ in 0..batch {
                assert_eq!(ver.verify(vk, pi, pf), Ok(true));
            }
            v[i].push(t.elapsed().as_secs_f64() * 1e3 / batch as f64);
            let t = Instant::now();
            for _ in 0..batch {
                let b = codec::decompress(comp, *log_n).unwrap();
                assert_eq!(ver.verify(vk, pi, &b), Ok(true));
            }
            dv[i].push(t.elapsed().as_secs_f64() * 1e3 / batch as f64);
        }
    }
    for (i, d) in dirs.iter().enumerate() {
        let mut x = v[i].clone();
        x.sort_by(|a, b| a.partial_cmp(b).unwrap());
        let mut y = dv[i].clone();
        y.sort_by(|a, b| a.partial_cmp(b).unwrap());
        println!("{d}: verify median {:.2} ms (min {:.2}); decode+verify median {:.2} ms; rounds {rounds} x {batch}", x[x.len() / 2], x[0], y[y.len() / 2]);
    }
}
