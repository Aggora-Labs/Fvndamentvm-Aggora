//! Story 2.4's measurements, in one re-runnable report: gate count, the verification key's `log_circuit_size`, the
//! proof under D-22, the transaction against D-18's <= 8 KB, prove and verify time.
//!
//!     cd circuits/payment/harness && cargo run --release --locked --bin measure
//!
//! Byte sizes are exact and repeatable. Times are for the machine printed at the top and its load at the time: read
//! them as that machine's, not as a specification. Nothing here is a claim about soundness (I-9).
use agc_payment_harness::bbapi::{words, Bb, Verifier};
use agc_payment_harness::flow::Circuit;
use agc_payment_harness::params::Params;
use agc_payment_harness::spend::{build, SpendParams, PUBLIC_INPUT_WORDS};
use agc_payment_harness::toolchain::{bb_gates, run, vk_log_circuit_size, vk_num_public_inputs, Timed, Work, EVM, EVM_NO_ZK, POSEIDON2};
use std::process::{Command, Stdio};
use std::time::Instant;
use vbench::codec;

const BUDGET_B: usize = 8_000; // D-18's "8 KB", counted as the story counts it: 1 KB = 1,000 B
const BUDGET_KIB_B: usize = 8_192;

fn machine() -> String {
    let cpu = std::fs::read_to_string("/proc/cpuinfo")
        .ok()
        .and_then(|s| s.lines().find(|l| l.starts_with("model name")).map(|l| l.split(':').nth(1).unwrap_or("").trim().to_string()))
        .unwrap_or_default();
    let load = std::fs::read_to_string("/proc/loadavg").unwrap_or_default();
    let load = load.split_whitespace().take(3).collect::<Vec<_>>().join(" ");
    let threads = std::thread::available_parallelism().map(|n| n.get()).unwrap_or(0);
    format!("{cpu}, {threads} threads, load average (1/5/15 min) {load}")
}

fn sha256(bytes: &[u8]) -> String {
    use std::io::Write;
    let mut c = Command::new("sha256sum").stdin(Stdio::piped()).stdout(Stdio::piped()).spawn().expect("sha256sum");
    c.stdin.take().unwrap().write_all(bytes).unwrap();
    let o = c.wait_with_output().unwrap();
    String::from_utf8_lossy(&o.stdout).split_whitespace().next().unwrap_or("").to_string()
}

fn median(mut v: Vec<f64>) -> f64 {
    v.sort_by(|a, b| a.partial_cmp(b).unwrap());
    v[v.len() / 2]
}

/// gates, log_circuit_size and proof bytes of the circuit with `CT_LEN` set to `ct_len` (a scratch copy).
fn at_ct_len(ct_len: usize) -> (u64, u64, usize) {
    let w = Work::new(&format!("measure_ct{ct_len}"));
    let p = w.read("src/params.nr");
    let cur = Params::read().ct_len;
    let (old, new) = (format!("pub global CT_LEN: u32 = {cur};"), format!("pub global CT_LEN: u32 = {ct_len};"));
    // A replacement that finds nothing would leave every row of the CT_LEN table measuring the same circuit.
    assert_eq!(p.matches(old.as_str()).count(), 1, "src/params.nr has no single line `{old}` to change");
    w.write("src/params.nr", &p.replace(&old, &new));
    assert!(w.compile().ok, "compile with CT_LEN = {ct_len}");
    let gates = bb_gates(&w.circuit_json());
    let out = w.dir.join("vk_out");
    assert!(agc_payment_harness::toolchain::bb_write_vk(&w.circuit_json(), EVM, &out).ok);
    let vk = std::fs::read(out.join("vk")).unwrap();
    let log_n = vk_log_circuit_size(&vk);
    (gates, log_n, codec::proof_bytes(log_n as usize))
}

fn main() {
    let prm = Params::read();
    println!("machine: {}", machine());
    let v = |c: &str, a: &str| run(Command::new(c).arg(a)).stdout.lines().next().unwrap_or("").to_string();
    println!("nargo:   {}", v("nargo", "--version"));
    println!("bb:      {}", v("bb", "--version"));
    println!("CT_LEN = {} B [DECIDED - D-33 item 7: epk (32) || AEAD ciphertext (56)]\n", prm.ct_len);

    let c = Circuit::new("measure");
    let gates = bb_gates(&c.work.circuit_json());
    let mut bb = Bb::new();
    let s = build(&mut bb, &SpendParams::default(), &prm);

    // ---- proof ------------------------------------------------------------------------------------------------------
    let first = c.prove("m0", &s, EVM).expect("prove");
    let vk = first.vk.clone();
    let log_n = vk_log_circuit_size(&vk) as usize;
    println!("== circuit ==");
    println!("gates (bb gates, before bb's own overhead): {gates}   [test circuit: 8,979; 2x = 17,958]");
    println!("log_circuit_size (the vk's first word):     {log_n}   (2^{log_n} = {} gates)  [ceiling: 14 (D-33 item 4); crossing it is an Ask First]", 1usize << log_n);
    println!("public-input words in the vk:               {} = {} + 8 pairing-object words", vk_num_public_inputs(&vk), PUBLIC_INPUT_WORDS);
    println!("vk: {} B, sha256 {}", vk.len(), sha256(&vk));
    assert_eq!(words(&first.public_inputs), s.stmt.words());

    println!("\n== proof, D-22 configuration (UltraHonk, zero-knowledge, Keccak transcript: bb -t evm) ==");
    let proof_b = first.proof.len();
    println!("proof: {proof_b} B = 2,624 + 384 x {log_n} [{}]", if proof_b == 2624 + 384 * log_n { "formula holds" } else { "FORMULA DOES NOT HOLD" });
    let comp = codec::compress(&first.proof, log_n).expect("compress");
    let back = codec::decompress(&comp, log_n).expect("decompress");
    let mut ver = Verifier::new();
    assert_eq!(back, first.proof, "the codec round trip must be byte-identical");
    assert_eq!(ver.verify(&vk, &s.stmt.words(), &back), Ok(true), "the decompressed proof must verify");
    println!("proof, the wire form (D-33: points compressed, pairing object not sent): {} B (-{} B); round trip byte-identical, decoded proof verifies", comp.len(), proof_b - comp.len());
    println!("public inputs as bb writes them: {} B ({} words); the node rebuilds them, they are not sent", first.public_inputs.len(), first.public_inputs.len() / 32);
    let nz = c.prove_witness("m0", EVM_NO_ZK).expect("no-zk");
    let pq = c.prove_witness("m0", POSEIDON2).expect("poseidon2");
    println!("for comparison, and REJECTED by the genesis key: -no-zk {} B, Poseidon2 transcript {} B", nz.proof.len(), pq.proof.len());

    // ---- prove and verify time ---------------------------------------------------------------------------------------
    let mut ts: Vec<Timed> = Vec::new();
    for _ in 0..5 {
        let p = c.prove_witness("m0", EVM).expect("prove");
        ts.push(p.timed.expect("/usr/bin/time"));
    }
    println!("\n== time (this machine) ==");
    println!("prove (bb prove, 5 runs, median): {:.2} s wall, {:.2} s CPU, {} MB peak", median(ts.iter().map(|t| t.wall_s).collect()), median(ts.iter().map(|t| t.cpu_s).collect()), ts.iter().map(|t| t.rss_mb).max().unwrap());
    let n = 200;
    let t = Instant::now();
    for _ in 0..n {
        assert_eq!(ver.verify(&vk, &s.stmt.words(), &first.proof), Ok(true));
    }
    let v_ms = t.elapsed().as_secs_f64() * 1e3 / n as f64;
    let t = Instant::now();
    for _ in 0..n {
        let bytes = codec::decompress(&comp, log_n).unwrap();
        assert_eq!(ver.verify(&vk, &s.stmt.words(), &bytes), Ok(true));
    }
    let dv_ms = t.elapsed().as_secs_f64() * 1e3 / n as f64;
    println!("verify through barretenberg-rs (PipeBackend: a resident `bb` over a pipe; keccak, ZK on, one thread, {n} runs): {v_ms:.2} ms; decode + verify {dv_ms:.2} ms");

    // ---- the transaction ---------------------------------------------------------------------------------------------
    // What a transaction must carry that is not the proof, from the circuit's own interface. The wire format is Story 2.6's;
    // this is what any format has to hold, each field at the narrowest width that is exact.
    let rows: Vec<(&str, usize, &str)> = vec![
        ("nullifier", 32, "public input; the node checks it is unspent"),
        ("recipient's commitment", 32, "public input; appended to the note tree"),
        ("change commitment", 32, "public input; appended to the note tree"),
        ("root", 32, "public input; a 4-byte reference into the root window would be smaller, the full root is counted"),
        ("city", 2, "CITY_ID_BOUND = 65,536 (D-211)"),
        ("age", 2, "a u16 (65,535 epochs, about 5,400 years): the TRUE age, never clamped, since the circuit proves stamp + age = epoch"),
        ("owed", 8, "u64"),
        ("fee", 8, "u64"),
        ("epoch", 4, "u32; may be derivable from the block, counted to be safe"),
        ("recipient's ciphertext", prm.ct_len, "CT_LEN (D-33 item 7)"),
        ("recipient's tag field", prm.tag_len, "D-17: 32 bytes, byte 0 the view tag"),
        ("change note's ciphertext", prm.ct_len, "CT_LEN (D-33 item 7)"),
        ("change note's tag field", prm.tag_len, "D-17"),
    ];
    let rest: usize = rows.iter().map(|r| r.1).sum();
    println!("\n== the transaction: what is not the proof [DERIVED from the circuit's interface; wire format is Story 2.6's] ==");
    for (what, b, why) in &rows {
        println!("  {what:<26} {b:>4} B   {why}");
    }
    println!("  {:<26} {:>4} B   not sent: k (the node reads it from the frozen table by age), the two ciphertext digests (the node recomputes them)", "(nothing)", 0);
    println!("  {:<26} {:>4} B   = 216 + 2 x CT_LEN", "non-proof total", rest);
    let row = |label: &str, proof: usize| {
        let tx = proof + rest;
        println!(
            "  {label:<46} proof {proof:>5} B + {rest} B = {tx:>5} B   vs 8,000 B: {}   vs 8,192 B: {}",
            if tx <= BUDGET_B { format!("WITHIN, {} B to spare", BUDGET_B - tx) } else { format!("A MISS, by {} B", tx - BUDGET_B) },
            if tx <= BUDGET_KIB_B { format!("within, {} B to spare", BUDGET_KIB_B - tx) } else { format!("a miss, by {} B", tx - BUDGET_KIB_B) }
        );
    };
    println!("\n== against D-18's <= 8 KB (D-33 item 3: 8 KB is 8,000 B) ==");
    row("uncompressed proof (D-22 as bb writes it)", proof_b);
    row("wire form (D-33)", comp.len());
    let room = BUDGET_B.saturating_sub(comp.len());
    println!("  the non-proof part may be up to {room} B with compression (it is {rest} B); at the 2^14 ceiling, {} B (it is {rest} B)", BUDGET_B - codec::compressed_bytes(14));

    // ---- what CT_LEN does to the circuit -----------------------------------------------------------------------------
    println!("\n== what CT_LEN does to the circuit (a scratch copy of the circuit at each length) ==");
    println!("  CT_LEN | gates | log_circuit_size | proof (uncompressed) | proof (compressed)");
    for ct in [68usize, 100, 148, 200, 400] {
        let (g, l, pb) = if ct == prm.ct_len { (gates, log_n as u64, proof_b) } else { at_ct_len(ct) };
        println!("  {ct:>6} | {g:>5} | {l:>16} | {pb:>20} | {:>18}", codec::compressed_bytes(l as usize));
    }
}
