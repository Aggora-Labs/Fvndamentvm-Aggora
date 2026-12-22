// In-process verify: UltraHonk ZK, Poseidon2 transcript (noir-recursive) vs Keccak (evm), and (Story 1.19)
// the compressed-point codec against the same pinned verifier.
//
//   cargo run --release -- ../b1 300      (B=1: 2^14 gates; ../b4: 2^15; ../b16: 2^16)
//
// Every claim the codec section makes is asserted, so a non-zero exit means a claim failed.
use barretenberg_rs::{backends::PipeBackend, generated_types::ProofSystemSettings, BarretenbergApi};
use std::collections::BTreeSet;
use std::time::Instant;
use vbench::codec::{self, Reject, WORD};

/// The 392 B of a transaction that is not proof: `216 + 2 × CT_LEN` at `CT_LEN` 88 (nullifier 32, root 32,
/// epoch 4, accounting 12, fee 8, 2 × 152 B outputs). `[MEASURED]` itemisation, Story 1.6 / D-32; it was a
/// derived ~352 B when Story 1.19 ran.
const TX_REST_B: usize = 392;
/// D-18. The story counts 1 KB as 1,000 B (8,352 B is "a miss by ~0.35 KB").
const BUDGET_B: usize = 8_000;

fn chunks(p: &str) -> Vec<Vec<u8>> { std::fs::read(p).unwrap().chunks(32).map(|c| c.to_vec()).collect() }

fn settings(h: &str) -> ProofSystemSettings {
    ProofSystemSettings { ipa_accumulation: false, oracle_hash_type: h.into(), disable_zk: false, optimized_solidity_verifier: false }
}

/// The pinned verifier, and a count of how many times it was called.
struct Verifier { api: BarretenbergApi<PipeBackend>, calls: usize }
impl Verifier {
    fn fresh() -> BarretenbergApi<PipeBackend> { BarretenbergApi::new(PipeBackend::new("bb", Some(1)).unwrap()) }
    fn new() -> Self { Verifier { api: Self::fresh(), calls: 0 } }
    /// `proof` is the exact uncompressed upstream byte string.
    fn verify(&mut self, vk: &[u8], pi: &[Vec<u8>], proof: &[u8]) -> Result<bool, String> {
        self.calls += 1;
        let pf: Vec<Vec<u8>> = proof.chunks(WORD).map(|c| c.to_vec()).collect();
        match self.api.circuit_verify(vk, pi.to_vec(), pf, settings("keccak")) {
            Ok(r) => Ok(r.verified),
            Err(e) => { self.api = Self::fresh(); Err(e.to_string()) }
        }
    }
}

#[derive(Debug)]
enum Outcome { Rejected(Reject), Verified(bool), VerifierError(String) }

/// The node's path: decode, and only if that succeeds hand the decoded upstream bytes to the verifier.
/// The verifier is never given the compressed form.
fn decode_then_verify(v: &mut Verifier, vk: &[u8], pi: &[Vec<u8>], comp: &[u8], log_n: usize) -> Outcome {
    match codec::decompress(comp, log_n) {
        Err(r) => Outcome::Rejected(r),
        Ok(bytes) => match v.verify(vk, pi, &bytes) { Ok(b) => Outcome::Verified(b), Err(e) => Outcome::VerifierError(e) },
    }
}

fn machine() -> String {
    let cpu = std::fs::read_to_string("/proc/cpuinfo").ok()
        .and_then(|s| s.lines().find(|l| l.starts_with("model name")).map(|l| l.split(':').nth(1).unwrap_or("").trim().to_string()))
        .unwrap_or_default();
    let load = std::fs::read_to_string("/proc/loadavg").unwrap_or_default();
    let load = load.split_whitespace().take(3).collect::<Vec<_>>().join(" ");
    let threads = std::thread::available_parallelism().map(|n| n.get()).unwrap_or(0);
    format!("{cpu}, {threads} threads, load average (1/5/15 min) {load}")
}

fn be_u64(w: &[u8]) -> u64 { assert!(w[..24].iter().all(|b| *b == 0)); u64::from_be_bytes(w[24..].try_into().unwrap()) }

fn main() {
    let dir = std::env::args().nth(1).unwrap();
    let n: usize = std::env::args().nth(2).unwrap().parse().unwrap();
    println!("machine: {}", machine());
    let mut api = BarretenbergApi::new(PipeBackend::new("bb", Some(1)).unwrap());
    let cases = [("noir-recursive", "poseidon2"), ("evm", "keccak")];
    let load = |t: &str| (std::fs::read(format!("{dir}/out_{t}/vk")).unwrap(),
                         chunks(&format!("{dir}/out_{t}/public_inputs")),
                         chunks(&format!("{dir}/out_{t}/proof")));
    let set = |h: &str| settings(h);
    for (t, h) in cases {
        let (vk, pi, pf) = load(t);
        let ok = api.circuit_verify(&vk, pi.clone(), pf.clone(), set(h)).unwrap().verified;
        let mut bad = pi.clone(); let l = bad.len() - 1; bad[l][31] ^= 1;
        let rej = !api.circuit_verify(&vk, bad, pf.clone(), set(h)).unwrap().verified;
        println!("{t}: proof {} B, verifies={ok}, tampered owed rejected={rej}", pf.len() * 32);
    }
    for round in 0..2 {
        for (t, h) in cases {
            let (vk, pi, pf) = load(t);
            let s = Instant::now();
            for _ in 0..n { assert!(api.circuit_verify(&vk, pi.clone(), pf.clone(), set(h)).unwrap().verified); }
            println!("round {round} {t}: {:.2} ms/verify over {n}", s.elapsed().as_secs_f64() * 1e3 / n as f64);
        }
    }
    drop(api);
    codec_section(&dir, n);
}

fn codec_section(dir: &str, n: usize) {
    println!("\n== Story 1.19: compressed curve points, {dir} ==");
    let vk = std::fs::read(format!("{dir}/out_evm/vk")).unwrap();
    let pi = chunks(&format!("{dir}/out_evm/public_inputs"));
    let proof = std::fs::read(format!("{dir}/out_evm/proof")).unwrap();
    // The vk's first two words are log2(circuit size) and the number of public inputs (incl. the 8 pairing words).
    let log_n = be_u64(&vk[..WORD]) as usize;
    println!("log_n = {log_n} (from the vk: 2^{log_n} = {} gates), {} public-input words + 8 pairing words in the proof",
             1usize << log_n, be_u64(&vk[WORD..2 * WORD]) as usize - 8);
    assert_eq!(proof.len(), codec::proof_bytes(log_n), "the layout's length must equal the proof bb wrote");
    let mut v = Verifier::new();

    // 1. Size, round trip, verify.
    let comp = codec::compress(&proof, log_n).expect("compress");
    let back = codec::decompress(&comp, log_n).expect("decompress");
    assert_eq!(back, proof, "round trip must reproduce upstream's bytes exactly");
    let base = v.verify(&vk, &pi, &proof).unwrap();
    let dec = v.verify(&vk, &pi, &back).unwrap();
    assert!(base && dec, "upstream and decoded proofs must both verify");
    std::fs::write(format!("{dir}/out_evm/proof.compressed"), &comp).unwrap();
    let points = codec::point_count(log_n);
    let tx = comp.len() + TX_REST_B;
    println!("proof: {} B uncompressed ({} points x 64 B), {} B compressed (-{} B) [MEASURED]", proof.len(), points, comp.len(), proof.len() - comp.len());
    println!("round trip: byte-identical={}, upstream verifies={base}, decoded verifies={dec}", back == proof);
    println!("transaction: {} B compressed + {} B rest [DERIVED] = {} B against D-18's {} B: {} ({:+} B); uncompressed would be {} B ({:+} B)",
             comp.len(), TX_REST_B, tx, BUDGET_B, if tx <= BUDGET_B { "WITHIN" } else { "A MISS" }, tx as i64 - BUDGET_B as i64,
             proof.len() + TX_REST_B, (proof.len() + TX_REST_B) as i64 - BUDGET_B as i64);
    println!("room left for the non-proof part at this size: {} B (derived {} B)", BUDGET_B as i64 - comp.len() as i64, TX_REST_B);

    // 2. The matrix, on the real proof. Each row is decoded by the node's path; a rejected row must not reach the verifier.
    println!("\nrow | outcome | reason | verifier calls");
    let mut reasons: BTreeSet<&'static str> = BTreeSet::new();
    let pt_word = |j: usize| j * WORD; // compressed word of point j, j < 10 (the pairing object is not sent)
    let mut run = |v: &mut Verifier, row: &str, pi: &[Vec<u8>], m: &[u8], want: Option<&'static str>, want_verified: Option<bool>| {
        let before = v.calls;
        let o = decode_then_verify(v, &vk, pi, m, log_n);
        let calls = v.calls - before;
        match (&o, want, want_verified) {
            (Outcome::Rejected(r), Some(w), None) => { assert_eq!(r.reason(), w, "{row}: {r}"); assert_eq!(calls, 0, "{row}: a rejected row must never reach the verifier"); reasons.insert(w); }
            (Outcome::Verified(b), None, Some(w)) => { assert_eq!(*b, w, "{row}"); assert_eq!(calls, 1); }
            _ => panic!("{row}: unexpected outcome {o:?}"),
        }
        println!("{row} | {} | {} | {calls}", match &o { Outcome::Rejected(_) => "rejected before verification", Outcome::Verified(true) => "verifies", Outcome::Verified(false) => "decodes, fails to verify", Outcome::VerifierError(e) => e.as_str() },
                 match &o { Outcome::Rejected(r) => r.reason(), _ => "-" });
    };
    run(&mut v, "valid proof", &pi, &comp, None, Some(true));

    let p_hex = "30644e72e131a029b85045b68181585d97816a916871ca8d3c208c16d87cfd47";
    let p_bytes: Vec<u8> = (0..WORD).map(|i| u8::from_str_radix(&p_hex[2 * i..2 * i + 2], 16).unwrap()).collect();
    // x >= p: x = p, and x = 2^254 - 1 (every value bit set, no flag)
    for (label, xw) in [("x = p", p_bytes.clone()), ("x = 2^254-1", { let mut w = vec![0xffu8; WORD]; w[0] = 0x3f; w })] {
        let mut m = comp.clone(); m[pt_word(1)..pt_word(1) + WORD].copy_from_slice(&xw);
        run(&mut v, &format!("x >= p ({label})"), &pi, &m, Some("x-not-reduced"), None);
    }
    // x with no y on the curve: bump x until decode says so
    {
        let mut m = comp.clone();
        let mut found = false;
        for d in 1u16..256 {
            let mut t = comp.clone();
            let w = &mut t[pt_word(3)..pt_word(3) + WORD];
            w[0] &= 0x7f; // clear the sign; x stays reduced, far below p
            w[31] = w[31].wrapping_add(d as u8);
            if matches!(codec::decompress(&t, log_n), Err(Reject::NotOnCurve { .. })) { m = t; found = true; break; }
        }
        assert!(found);
        run(&mut v, "off-curve x", &pi, &m, Some("not-on-curve"), None);
    }
    // wrong sign bit: decodes to the other point, so it must differ from the proof and fail verification
    {
        let mut m = comp.clone(); m[pt_word(5)] ^= 0x80;
        assert_ne!(codec::decompress(&m, log_n).unwrap(), proof);
        run(&mut v, "wrong sign bit", &pi, &m, None, Some(false));
    }
    // stray flag bits
    { let mut m = comp.clone(); m[pt_word(4)] |= 0x40; run(&mut v, "stray flag bit 254", &pi, &m, Some("stray-flag-bits"), None); }
    { let mut m = comp.clone(); m[pt_word(4)] |= 0xc0; run(&mut v, "stray flag bit 254 + sign", &pi, &m, Some("stray-flag-bits"), None); }
    // tampered owed: a public input changes, the proof is untouched
    { let mut bad = pi.clone(); let l = bad.len() - 1; bad[l][31] ^= 1; run(&mut v, "tampered owed", &bad, &comp, None, Some(false)); }
    // the identity: one encoding decodes (to (0,0), and the proof no longer verifies); a second is refused
    { let mut m = comp.clone(); m[pt_word(2)..pt_word(2) + WORD].fill(0); run(&mut v, "identity word (all zero) in place of a point", &pi, &m, None, Some(false)); }
    { let mut m = comp.clone(); m[pt_word(2)..pt_word(2) + WORD].fill(0); m[pt_word(2)] = 0x80; run(&mut v, "identity with sign set", &pi, &m, Some("infinity-with-sign"), None); }
    // beyond the matrix: a scalar >= r, a wrong length. (A pairing object cannot be sent: D-33 item 2.)
    { let mut m = comp.clone(); let s = 10 * WORD; m[s..s + WORD].fill(0xff); run(&mut v, "scalar >= r (beyond the matrix)", &pi, &m, Some("scalar-not-reduced"), None); }
    { run(&mut v, "compressed proof one byte short", &pi, &comp[..comp.len() - 1], Some("wrong-length"), None); }
    assert_ne!(proof.len(), comp.len());
    println!("distinct rejection reasons exercised: {} {:?}", reasons.len(), reasons);
    assert_eq!(reasons.len(), 6, "each rejected row class must have its own reason");

    let pairing_zero = proof[..codec::PAIRING_WORDS * WORD].iter().all(|b| *b == 0);
    println!("\npairing-point object (the first 8 words = 256 B): {} [MEASURED]",
             if pairing_zero { "ALL ZERO: the default, because the circuit verifies no proof inside itself" } else { "NON-ZERO" });
    // 3. What does the upstream verifier itself accept? Informational: it says which encodings the
    //    codec must close, since a proof with a second accepted byte string has a second transaction id.
    println!("\nupstream leniency probe (the pinned verifier, uncompressed bytes; accepted = a second encoding exists upstream)");
    {
        let words = proof.len() / WORD;
        let kinds = codec::layout(log_n).unwrap();
        let first_scalar = kinds.iter().position(|k| *k == codec::Kind::Scalar).unwrap();
        let first_point = kinds.iter().position(|k| *k == codec::Kind::PointX).unwrap();
        assert!(first_scalar < words && first_point < words);
        // big-endian 256-bit add of a big-endian constant (wraps never: inputs are < 2^254)
        let add = |w: &mut [u8], k: &[u8]| { let mut c = 0u16; for i in (0..WORD).rev() { let s = w[i] as u16 + k[i] as u16 + c; w[i] = s as u8; c = s >> 8; } assert_eq!(c, 0); };
        let r_hex = "30644e72e131a029b85045b68181585d2833e84879b9709143e1f593f0000001";
        let r_bytes: Vec<u8> = (0..WORD).map(|i| u8::from_str_radix(&r_hex[2 * i..2 * i + 2], 16).unwrap()).collect();
        let probes: Vec<(&str, Vec<u8>)> = vec![
            ("baseline: the unmodified proof", proof.clone()),
            ("a scalar word + r", { let mut m = proof.clone(); add(&mut m[first_scalar * WORD..(first_scalar + 1) * WORD], &r_bytes); m }),
            ("a point's x + p (y unchanged)", { let mut m = proof.clone(); add(&mut m[first_point * WORD..(first_point + 1) * WORD], &p_bytes); m }),
            ("a point's y + p (x unchanged)", { let mut m = proof.clone(); add(&mut m[(first_point + 1) * WORD..(first_point + 2) * WORD], &p_bytes); m }),
            ("a point's y -> p - y (the sign flip)", { let mut m = proof.clone();
                // p - y
                let y: Vec<u8> = m[(first_point + 1) * WORD..(first_point + 2) * WORD].to_vec();
                let mut r = p_bytes.clone(); let mut b = 0i16; for i in (0..WORD).rev() { let d = r[i] as i16 - y[i] as i16 - b; if d < 0 { r[i] = (d + 256) as u8; b = 1 } else { r[i] = d as u8; b = 0 } }
                m[(first_point + 1) * WORD..(first_point + 2) * WORD].copy_from_slice(&r); m }),
            ("pairing object: P0.x + p, re-split into limbs", { let mut m = proof.clone();
                let mut coord = [0u8; WORD]; coord[..15].copy_from_slice(&m[WORD + 17..2 * WORD]); coord[15..].copy_from_slice(&m[15..WORD]);
                add(&mut coord, &p_bytes);
                // lo = low 136 bits, hi = high 120 bits
                m[..WORD].fill(0); m[15..WORD].copy_from_slice(&coord[15..]);
                m[WORD..2 * WORD].fill(0); m[WORD + 17..2 * WORD].copy_from_slice(&coord[..15]); m }),
        ];
        // The limb-alias probe needs a NON-zero pairing object (hi >= 1 to borrow from). AGC's circuit does no
        // recursion, so its pairing object is the default, all zero: the probe cannot be built, and is not run.
        let mut probes = probes;
        let hi_nonzero = proof[WORD..2 * WORD].iter().any(|b| *b != 0);
        if hi_nonzero {
            let mut m = proof.clone();
            let mut k = 2 * WORD; loop { k -= 1; if m[k] != 0 { m[k] -= 1; break } else { m[k] = 0xff } }
            m[14] = m[14].wrapping_add(1); // lo += 2^136 (bytes 15.. hold the low 136 bits; byte 14 bit 0 is 2^136)
            probes.push(("pairing object: P0.x lo + 2^136, hi - 1 (same coordinate)", m));
        }
        for (i, (label, m)) in probes.into_iter().enumerate() {
            if i > 0 { assert_ne!(m, proof, "probe '{label}' must actually change the proof"); }
            let r = v.verify(&vk, &pi, &m);
            let accepted = matches!(r, Ok(true));
            let s = match r { Ok(true) => "ACCEPTED".to_string(), Ok(false) => "rejected".to_string(), Err(e) => format!("rejected (verifier error: {})", e.chars().take(70).collect::<String>()) };
            // The codec's answer for the same bytes. Whatever upstream accepts in a second form, the codec must refuse.
            let c = match codec::compress(&m, log_n) { Ok(_) => "codec: compresses".to_string(), Err(e) => format!("codec: refuses ({})", e.reason()) };
            println!("  {label}: {s}; {c}");
            if accepted && i > 0 { assert!(codec::compress(&m, log_n).is_err(), "'{label}' is a second encoding upstream accepts: the codec must refuse it"); }
        }
        if !hi_nonzero { println!("  pairing object: (lo + 2^136, hi - 1) alias: NOT RUN, hi = 0 (the pairing object is all zero, see above)"); }
    }

    // 4. Time.
    let t = Instant::now(); for _ in 0..n { std::hint::black_box(codec::compress(std::hint::black_box(&proof), log_n).unwrap()); }
    let c_us = t.elapsed().as_secs_f64() * 1e6 / n as f64;
    let t = Instant::now(); for _ in 0..n { std::hint::black_box(codec::decompress(std::hint::black_box(&comp), log_n).unwrap()); }
    let d_us = t.elapsed().as_secs_f64() * 1e6 / n as f64;
    // verify alone and decode+verify, interleaved so both see the same load
    let (mut v_t, mut dv_t) = (std::time::Duration::ZERO, std::time::Duration::ZERO);
    for _ in 0..n {
        let t = Instant::now(); assert!(v.verify(&vk, &pi, &proof).unwrap()); v_t += t.elapsed();
        let t = Instant::now(); match decode_then_verify(&mut v, &vk, &pi, &comp, log_n) { Outcome::Verified(true) => {}, o => panic!("{o:?}") } dv_t += t.elapsed();
    }
    let (v_ms, dv_ms) = (v_t.as_secs_f64() * 1e3 / n as f64, dv_t.as_secs_f64() * 1e3 / n as f64);
    println!("\ntime over {n} runs, one thread: compress {c_us:.1} us, decompress {d_us:.1} us ({} points), verify alone {v_ms:.2} ms, decode+verify {dv_ms:.2} ms (decode alone is {:.1}% of verify; decode+verify is {:.1}% over verify alone)",
             points, 100.0 * d_us / 1e3 / v_ms, 100.0 * (dv_ms / v_ms - 1.0));
    println!("machine at the end: {}", machine());
    println!("codec section: all assertions held");
}
