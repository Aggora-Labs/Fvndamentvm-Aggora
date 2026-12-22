//! Prover benchmark. usage: provebench <fn> <input-file> <reps> <prog1.aleo> [prog2.aleo ...]
//! Programs are added in order (dependencies first); <fn> is called on the LAST program.
//! Reports key synthesis and proving separately, and the size of the single proof.
use snarkvm::algorithms::snark::varuna::VarunaVersion;
use snarkvm::circuit::AleoV0;
use snarkvm::ledger::query::Query;
use snarkvm::ledger::store::{BlockStore, helpers::memory::BlockMemory};
use snarkvm::prelude::*;
use std::time::Instant;

type N = MainnetV0;
type A = AleoV0;

fn main() -> anyhow::Result<()> {
    let args: Vec<String> = std::env::args().collect();
    let fname = Identifier::<N>::from_str(&args[1])?;
    let input = std::fs::read_to_string(&args[2])?;
    let reps = args[3].parse::<usize>()?;
    let rng = &mut TestRng::default();
    let process = Process::<N>::load()?;
    let mut programs = vec![];
    for path in &args[4..] {
        let p = Program::<N>::from_str(&std::fs::read_to_string(path)?)?;
        process.lock().add_program(&p)?;
        programs.push(p);
    }
    let t = Instant::now();
    for p in &programs {
        for f in p.functions().keys() {
            process.synthesize_key::<A, _>(p.id(), f, rng)?;
        }
    }
    println!("keygen_all_s={:.2}", t.elapsed().as_secs_f64());
    let target = programs.last().unwrap();
    println!("vk_bytes={}", process.get_verifying_key(target.id(), &fname)?.to_bytes_le()?.len());
    let pk = PrivateKey::<N>::new(rng)?;
    let block_store = BlockStore::<N, BlockMemory<N>>::open(aleo_std::StorageMode::new_test(None))?;
    for r in 0..reps {
        let inputs = vec![Value::<N>::from_str(input.trim())?];
        let t = Instant::now();
        let auth = process.authorize::<A, _>(&pk, target.id(), fname, inputs.iter(), rng)?;
        let (_, mut trace) = process.execute::<A, _>(auth, rng)?;
        let witness_s = t.elapsed().as_secs_f64();
        trace.prepare(&Query::from(block_store.clone()))?;
        let t = Instant::now();
        let execution = trace.prove_execution::<A, _>("bench", VarunaVersion::V2, rng)?;
        let prove_s = t.elapsed().as_secs_f64();
        let proof_bytes = execution.proof().map(|p| p.to_bytes_le().map(|b| b.len()).unwrap_or(0)).unwrap_or(0);
        println!("rep={r} transitions={} witness_s={witness_s:.2} prove_s={prove_s:.2} proof_bytes={proof_bytes} execution_bytes={}",
                 execution.len(), execution.to_bytes_le()?.len());
    }
    Ok(())
}
