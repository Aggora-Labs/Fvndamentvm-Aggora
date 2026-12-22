//! Jawad's scratch measurement (2026-10-25): the payment circuit at a deeper note tree.
//! Kept in bench/note_tree_depth as the record of the 2026-10-25 run; not built by the repo (copy into a scratch harness). Usage: deeptree <depth> <u32|u64> [runs]
use agc_payment_harness::bbapi::{Bb, Verifier};
use agc_payment_harness::params::Params;
use agc_payment_harness::spend::{build, SpendParams};
use agc_payment_harness::toolchain::{bb_gates, bb_write_vk, run, vk_log_circuit_size, Work, EVM};
use std::process::Command;
use std::time::Instant;
use vbench::codec;

fn sha256(p: &std::path::Path) -> String {
    let o = run(Command::new("sha256sum").arg(p));
    o.stdout.split_whitespace().next().unwrap_or("").to_string()
}

fn median(mut v: Vec<f64>) -> f64 {
    v.sort_by(|a, b| a.partial_cmp(b).unwrap());
    v[v.len() / 2]
}

/// (wall s, cpu s = user+sys, peak RSS MB) of one `bb prove` with `threads` (HARDWARE_CONCURRENCY).
fn prove_once(w: &Work, vk: &std::path::Path, threads: Option<u32>, out: &std::path::Path) -> (f64, f64, f64) {
    std::fs::create_dir_all(out).unwrap();
    let tf = out.join("time");
    let mut c = Command::new("/usr/bin/time");
    c.args(["-f", "%e %U %S %M", "-o"]).arg(&tf).arg("bb").args(["prove", "-b"]).arg(w.circuit_json())
        .arg("-w").arg(w.witness("m")).arg("-k").arg(vk).args(["-t", EVM, "-o"]).arg(out);
    if let Some(t) = threads {
        c.env("HARDWARE_CONCURRENCY", t.to_string());
    }
    let o = run(&mut c);
    assert!(o.ok, "bb prove failed: {}", o.text());
    let s = std::fs::read_to_string(&tf).unwrap();
    let v: Vec<f64> = s.lines().last().unwrap().split_whitespace().map(|x| x.parse().unwrap()).collect();
    (v[0], v[1] + v[2], v[3] / 1024.0)
}

fn main() {
    let args: Vec<String> = std::env::args().collect();
    let depth: usize = args[1].parse().unwrap();
    let ty = args[2].as_str();
    let runs: usize = args.get(3).map(|s| s.parse().unwrap()).unwrap_or(5);
    assert!(ty == "u32" || ty == "u64");
    let name = format!("d{depth}_{ty}");
    let w = Work::new(&name);
    // the circuit at this depth
    let p = w.read("src/params.nr");
    let old = "pub global TREE_DEPTH: u32 = 32;";
    assert_eq!(p.matches(old).count(), 1);
    w.write("src/params.nr", &p.replace(old, &format!("pub global TREE_DEPTH: u32 = {depth};")));
    if ty == "u64" {
        let m = w.read("src/main.nr");
        assert_eq!(m.matches("pub index: u32,").count(), 1);
        w.write("src/main.nr", &m.replace("pub index: u32,", "pub index: u64,"));
        let t = w.read("src/tree.nr");
        assert_eq!(t.matches("index: u32").count(), 1);
        w.write("src/tree.nr", &t.replace("index: u32", "index: u64"));
    } else {
        assert!(depth <= 32, "a u32 index cannot address more than 2^32 leaves");
    }
    let t0 = Instant::now();
    let c = w.compile();
    assert!(c.ok, "compile: {}", c.text());
    let compile_s = t0.elapsed().as_secs_f64();
    let gates = bb_gates(&w.circuit_json());
    let acir = std::fs::metadata(w.circuit_json()).unwrap().len();
    let vkdir = w.dir.join("vk_out");
    assert!(bb_write_vk(&w.circuit_json(), EVM, &vkdir).ok);
    let vk_path = vkdir.join("vk");
    let vk = std::fs::read(&vk_path).unwrap();
    let log_n = vk_log_circuit_size(&vk) as usize;

    // a spend at this depth, the spent note in the top half of the tree so every level's bit is exercised
    let mut prm = Params::read();
    prm.tree_depth = depth;
    let mut bb = Bb::new();
    let index: u64 = (1u64 << (depth.min(64) - 1)) + 12345;
    let sp = SpendParams { index, ..SpendParams::default() };
    let s = build(&mut bb, &sp, &prm);
    let toml = s.prover_toml();
    let t0 = Instant::now();
    let e = w.execute("m", &toml);
    assert!(e.ok, "execute: {}", e.text());
    let exec_s = t0.elapsed().as_secs_f64();

    // one proof, checked
    let first = w.dir.join("p0");
    prove_once(&w, &vk_path, None, &first);
    let proof = std::fs::read(first.join("proof")).unwrap();
    let raw_formula = 2624 + 384 * log_n;
    let comp = codec::compress(&proof, log_n).expect("compress");
    let back = codec::decompress(&comp, log_n).expect("decompress");
    assert_eq!(back, proof);
    let mut ver = Verifier::new();
    assert_eq!(ver.verify(&vk, &s.stmt.words(), &back), Ok(true), "decompressed proof must verify");
    let cli = run(Command::new("bb").arg("verify").arg("-k").arg(&vk_path).arg("-p").arg(first.join("proof")).arg("-i").arg(first.join("public_inputs")).args(["-t", EVM]));
    assert!(cli.ok, "cli verify: {}", cli.text());
    // a wrong root must not verify (sanity: the proof is bound to the statement)
    let mut bad = s.stmt.words();
    bad[0][31] ^= 1;
    let badr = ver.verify(&vk, &bad, &proof);

    // prove timing: default threads, then one thread
    let mut def = vec![];
    let mut one = vec![];
    for i in 0..runs {
        def.push(prove_once(&w, &vk_path, None, &w.dir.join(format!("pd{i}"))));
    }
    for i in 0..runs {
        one.push(prove_once(&w, &vk_path, Some(1), &w.dir.join(format!("p1{i}"))));
    }
    // verify timing: 5 batches of 40 through the node's API (PipeBackend, one thread); and the CLI, 5 runs
    let mut vb = vec![];
    for _ in 0..5 {
        let t = Instant::now();
        for _ in 0..40 {
            assert_eq!(ver.verify(&vk, &s.stmt.words(), &proof), Ok(true));
        }
        vb.push(t.elapsed().as_secs_f64() * 1e3 / 40.0);
    }
    let mut vc = vec![];
    for _ in 0..5 {
        let t = Instant::now();
        let o = run(Command::new("bb").arg("verify").arg("-k").arg(&vk_path).arg("-p").arg(first.join("proof")).arg("-i").arg(first.join("public_inputs")).args(["-t", EVM]));
        assert!(o.ok);
        vc.push(t.elapsed().as_secs_f64() * 1e3);
    }
    let pk = |v: &Vec<(f64, f64, f64)>, f: fn(&(f64, f64, f64)) -> f64| median(v.iter().map(f).collect());
    let maxm = |v: &Vec<(f64, f64, f64)>| v.iter().map(|x| x.2).fold(0.0, f64::max);
    println!(
        "ROW depth={depth} index_ty={ty} gates={gates} log_n={log_n} acir_json_B={acir} vk_B={} vk_sha256={} proof_raw_B={} raw_formula_B={raw_formula} raw_formula_ok={} wire_B={} wire_formula_B={} raw_minus_wire_B={} payment_wire_B={} \
prove_def_wall_s={:.3} prove_def_cpu_s={:.3} prove_def_peak_MB={:.0} prove_1t_wall_s={:.3} prove_1t_cpu_s={:.3} prove_1t_peak_MB={:.0} verify_api_ms={:.2} verify_cli_ms={:.1} \
wrong_root={:?} witness_path_B={} prover_toml_B={} compile_s={compile_s:.2} execute_s={exec_s:.2} index={index} runs={runs}",
        vk.len(), sha256(&vk_path), proof.len(), proof.len() == raw_formula, comp.len(), codec::compressed_bytes(log_n), proof.len() - comp.len(), 392 + comp.len(),
        pk(&def, |x| x.0), pk(&def, |x| x.1), maxm(&def), pk(&one, |x| x.0), pk(&one, |x| x.1), maxm(&one),
        median(vb.clone()), median(vc.clone()), badr, depth * 32, toml.len()
    );
    println!("RAW def={def:?}\nRAW one={one:?}\nRAW verify_api_ms={vb:?}\nRAW verify_cli_ms={vc:?}");
}
