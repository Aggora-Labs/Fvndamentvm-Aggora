//! [RESEARCH-GRADE] Story 24.2: one measured run of one candidate. `measure.sh` repeats it under `/usr/bin/time -v`.

use std::time::Instant;

use agc_pq_migration_proof::{a, b, statement};

const VERIFIES: usize = 11;

fn median(mut v: Vec<f64>) -> f64 {
    v.sort_by(f64::total_cmp);
    v[v.len() / 2]
}

fn print(name: &str, setup_ms: f64, trace_ms: f64, prove_ms: f64, proof_bytes: usize, verify_ms: Vec<f64>, notes: &[String]) {
    println!("[RESEARCH-GRADE] candidate={name}");
    println!("setup_ms={setup_ms:.1} trace_ms={trace_ms:.1} prove_ms={prove_ms:.1}");
    println!("proof_bytes={proof_bytes}");
    println!("verify_ms_median={:.2} (of {} verifications)", median(verify_ms.clone()), verify_ms.len());
    for n in notes {
        println!("{n}");
    }
}

fn main() -> Result<(), String> {
    let which = std::env::args().nth(1).unwrap_or_default();
    let (w, public) = statement::sample();
    match which.as_str() {
        "a" | "a-nozk" => {
            let r = a::run(which == "a", &w, &public, VERIFIES)?;
            print(&which, r.setup_ms, r.trace_ms, r.prove_ms, r.proof.len(), r.verify_ms, &[r.shape, r.security]);
        },
        "b" => {
            let t = Instant::now();
            let trace = b::trace_table(&b::build_trace(&w).0);
            let trace_ms = t.elapsed().as_secs_f64() * 1e3;
            let t = Instant::now();
            let proof = b::prove(trace, &public)?;
            let prove_ms = t.elapsed().as_secs_f64() * 1e3;
            let security = b::security(&proof);
            let bytes = proof.to_bytes();
            let mut verify_ms = Vec::new();
            for _ in 0..VERIFIES {
                let t = Instant::now();
                b::verify(&bytes, &public)?;
                verify_ms.push(t.elapsed().as_secs_f64() * 1e3);
            }
            for flip in [true, false] {
                let mut other = public;
                if flip {
                    other.root[31] ^= 1;
                } else {
                    other.nullifier[31] ^= 1;
                }
                if b::verify(&bytes, &other).is_ok() {
                    return Err("the verifier accepted another public input".into());
                }
            }
            let shape = format!("trace {} rows x {} columns over the BN254 scalar field; NOT zero-knowledge", b::TRACE_LEN, b::WIDTH);
            print(&which, 0.0, trace_ms, prove_ms, bytes.len(), verify_ms, &[shape, security]);
        },
        _ => return Err("usage: pqmp a | a-nozk | b".into()),
    }
    Ok(())
}
