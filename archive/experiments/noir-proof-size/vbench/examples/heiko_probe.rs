// Heiko's probes for Story 1.19's codec (docs/research/spike-proof-size.md §9.1). Research-grade, and it proves nothing:
// it checks, against the real pinned verifier, that (X1, X2) the codec is injective in the single-bit and boundary-word
// neighbourhoods of real proofs, and (X3-X5) which alternate encodings upstream refuses.
// Run from archive/experiments/noir-proof-size/vbench:  cargo run --release --locked --example heiko_probe [dir-holding-b1-b4-b16]
// bb logs every verification to stderr; read the lines that start with X, or `2>&1 | grep -E '^(#|X)'`.
use std::collections::BTreeMap;
use barretenberg_rs::{backends::PipeBackend, generated_types::ProofSystemSettings, BarretenbergApi};
use vbench::codec::{self, Kind};

const W: usize = 32;
const P: [u8; 32] = hex32("30644e72e131a029b85045b68181585d97816a916871ca8d3c208c16d87cfd47");
const R: [u8; 32] = hex32("30644e72e131a029b85045b68181585d2833e84879b9709143e1f593f0000001");
// 2G, from the codec's independent vectors
const G2X: [u8; 32] = hex32("030644e72e131a029b85045b68181585d97816a916871ca8d3c208c16d87cfd3");
const G2Y: [u8; 32] = hex32("15ed738c0e0a7c92e7845f96b2ae9c0a68a6a449e3538fc7ff3ebf7a5a18a2c4");

const fn hexv(c: u8) -> u8 { match c { b'0'..=b'9' => c - b'0', b'a'..=b'f' => c - b'a' + 10, _ => panic!() } }
const fn hex32(s: &str) -> [u8; 32] {
    let b = s.as_bytes();
    let mut o = [0u8; 32];
    let mut i = 0;
    while i < 32 { o[i] = hexv(b[2 * i]) * 16 + hexv(b[2 * i + 1]); i += 1; }
    o
}
fn add(a: &[u8; 32], b: &[u8; 32]) -> Option<[u8; 32]> {
    let mut o = [0u8; 32];
    let mut c = 0u16;
    for i in (0..32).rev() { let s = a[i] as u16 + b[i] as u16 + c; o[i] = s as u8; c = s >> 8; }
    if c == 0 { Some(o) } else { None }
}
fn sub(a: &[u8; 32], b: &[u8; 32]) -> Option<[u8; 32]> { // a - b, None if a < b
    let mut o = [0u8; 32];
    let mut br = 0i16;
    for i in (0..32).rev() { let mut d = a[i] as i16 - b[i] as i16 - br; if d < 0 { d += 256; br = 1 } else { br = 0 } o[i] = d as u8; }
    if br == 0 { Some(o) } else { None }
}
fn small(v: u8) -> [u8; 32] { let mut o = [0u8; 32]; o[31] = v; o }
fn w32(x: &[u8]) -> [u8; 32] { x.try_into().unwrap() }
fn chunks(p: &str) -> Vec<Vec<u8>> { std::fs::read(p).unwrap().chunks(32).map(|c| c.to_vec()).collect() }
fn be_u64(w: &[u8]) -> u64 { u64::from_be_bytes(w[24..32].try_into().unwrap()) }
fn settings() -> ProofSystemSettings {
    ProofSystemSettings { ipa_accumulation: false, oracle_hash_type: "keccak".into(), disable_zk: false, optimized_solidity_verifier: false }
}
struct V { api: BarretenbergApi<PipeBackend>, calls: usize }
impl V {
    fn fresh() -> BarretenbergApi<PipeBackend> { BarretenbergApi::new(PipeBackend::new("bb", Some(1)).unwrap()) }
    fn new() -> Self { V { api: Self::fresh(), calls: 0 } }
    fn verify(&mut self, vk: &[u8], pi: &[Vec<u8>], proof: &[u8]) -> Result<bool, String> {
        self.calls += 1;
        let pf: Vec<Vec<u8>> = proof.chunks(W).map(|c| c.to_vec()).collect();
        match self.api.circuit_verify(vk, pi.to_vec(), pf, settings()) {
            Ok(r) => Ok(r.verified),
            Err(e) => { self.api = Self::fresh(); Err(e.to_string()) }
        }
    }
}
#[derive(Default, Debug)]
struct Tally { accepted: usize, rejected: usize, errored: usize, sample_err: Option<String> }
impl Tally {
    fn add(&mut self, r: Result<bool, String>) {
        match r { Ok(true) => self.accepted += 1, Ok(false) => self.rejected += 1,
                  Err(e) => { self.errored += 1; if self.sample_err.is_none() { self.sample_err = Some(e.chars().take(110).collect()) } } }
    }
    fn show(&self) -> String {
        format!("accepted {} | rejected {} | errored {}{}", self.accepted, self.rejected, self.errored,
                self.sample_err.as_ref().map(|e| format!("  (e.g. \"{e}\")")).unwrap_or_default())
    }
}

fn main() {
    let root = std::env::args().nth(1).unwrap_or_else(|| "..".to_string());
    let mut v = V::new();
    for b in ["b1", "b4", "b16"] {
        let dir = format!("{root}/{b}/out_evm");
        let vk = std::fs::read(format!("{dir}/vk")).unwrap();
        let pi = chunks(&format!("{dir}/public_inputs"));
        let proof = std::fs::read(format!("{dir}/proof")).unwrap();
        let log_n = be_u64(&vk[..W]) as usize;
        println!("\n################ {b}: log_n = {log_n}, {} public-input words, {} B proof", pi.len(), proof.len());
        assert!(v.verify(&vk, &pi, &proof).unwrap(), "baseline must verify");
        let kinds = codec::layout(log_n).unwrap();
        let comp = codec::compress(&proof, log_n).unwrap();

        // ---- X1: exhaustive Hamming-1 canonicity, both directions
        let mut viol = 0usize; let mut acc = 0usize; let mut by: BTreeMap<&'static str, usize> = BTreeMap::new();
        for i in 0..comp.len() { for bit in 0..8 {
            let mut m = comp.clone(); m[i] ^= 1 << bit;
            match codec::decompress(&m, log_n) {
                Ok(u) => { acc += 1; if codec::compress(&u, log_n).as_ref() != Ok(&m) { viol += 1; println!("VIOLATION (comp->up->comp) byte {i} bit {bit}"); } }
                Err(e) => *by.entry(e.reason()).or_default() += 1,
            }
        } }
        let mut viol2 = 0usize; let mut acc2 = 0usize;
        for i in 0..proof.len() { for bit in 0..8 {
            let mut m = proof.clone(); m[i] ^= 1 << bit;
            if let Ok(c) = codec::compress(&m, log_n) { acc2 += 1; if codec::decompress(&c, log_n).as_ref() != Ok(&m) { viol2 += 1; println!("VIOLATION (up->comp->up) byte {i} bit {bit}"); } }
        } }
        println!("X1 Hamming-1: compressed side {} flips: accepted {acc}, violations {viol}, refused by {:?}", comp.len() * 8, by);
        println!("X1 Hamming-1: uncompressed side {} flips: compress accepted {acc2}, violations {viol2}", proof.len() * 8);

        // ---- X2: boundary words at every compressed position
        let mut cands: Vec<[u8; 32]> = vec![[0u8; 32], small(1), sub(&R, &small(1)).unwrap(), R, add(&R, &small(1)).unwrap(),
            sub(&P, &small(1)).unwrap(), P, add(&P, &small(1)).unwrap(), [0xff; 32]];
        let mut hi = [0u8; 32]; hi[0] = 0x80; cands.push(hi);                 // sign only
        let mut sp = [0u8; 32]; sp[0] = 0x40; cands.push(sp);                 // spare only
        let mut sgn1 = small(1); sgn1[0] = 0x80; cands.push(sgn1);            // x=1 with sign
        let mut pm1 = sub(&P, &small(1)).unwrap(); pm1[0] |= 0x80; cands.push(pm1);
        let mut l136 = [0u8; 32]; l136[15] = 1; cands.push(l136);             // 2^136
        let mut l120 = [0u8; 32]; l120[17] = 1; cands.push(l120);             // 2^120
        let (mut x2, mut viol3) = (0usize, 0usize); let mut by2: BTreeMap<&'static str, usize> = BTreeMap::new();
        for c in 0..(comp.len() / W) { for w in &cands {
            let mut m = comp.clone(); m[c * W..(c + 1) * W].copy_from_slice(w);
            match codec::decompress(&m, log_n) {
                Ok(u) => { x2 += 1; if codec::compress(&u, log_n).as_ref() != Ok(&m) { viol3 += 1; println!("VIOLATION X2 word {c}"); } }
                Err(e) => *by2.entry(e.reason()).or_default() += 1,
            }
        } }
        println!("X2 boundary words: {} substitutions: accepted {x2}, violations {viol3}, refused by {:?}", (comp.len() / W) * cands.len(), by2);
        if b != "b1" && b != "b4" && b != "b16" { continue; }

        // ---- X3: is the pairing object bound by the verifier? (in-range changes, then out-of-range)
        let mut t_in = Tally::default(); let mut t_out = Tally::default();
        for i in 0..8 {
            let mut m = proof.clone(); let mut w = small(1); m[i * W..(i + 1) * W].copy_from_slice(&w); t_in.add(v.verify(&vk, &pi, &m));
            let mut m = proof.clone(); w = [0u8; 32]; if i % 2 == 0 { w[15] = 1 } else { w[17] = 1 } // 2^136 / 2^120: one past the limb bound
            m[i * W..(i + 1) * W].copy_from_slice(&w); t_out.add(v.verify(&vk, &pi, &m));
        }
        println!("X3 pairing word set to 1 (in range), 8 words:      {}", t_in.show());
        println!("X3 pairing word one past its bound, 8 words:       {}", t_out.show());
        println!("   (the pairing words in this proof: {:?})", (0..8).map(|i| proof[i * W..(i + 1) * W].iter().all(|x| *x == 0)).collect::<Vec<_>>());

        // ---- X4: public-input aliasing (outside the codec; Story 2.6's question)
        let mut t_alias = Tally::default(); let mut n_alias = 0;
        for j in 0..pi.len() {
            if let Some(a) = add(&w32(&pi[j]), &R) { n_alias += 1; let mut p2 = pi.clone(); p2[j] = a.to_vec(); t_alias.add(v.verify(&vk, &p2, &proof)); }
        }
        println!("X4 public input + r (aliases mod r), {n_alias} of {} words: {}", pi.len(), t_alias.show());
        let mut p3 = pi.clone(); p3.push(vec![0u8; 32]); let ex = v.verify(&vk, &p3, &proof);
        let p4: Vec<Vec<u8>> = pi[..pi.len() - 1].to_vec(); let mi = v.verify(&vk, &p4, &proof);
        println!("X4 one extra public input word: {ex:?}; one word missing: {mi:?}");

        // ---- X5: does any point's sign, or any point at all, go unchecked by the verifier?
        let (mut neg, mut swap, mut xp, mut yp, mut sc, mut scr) = (Tally::default(), Tally::default(), Tally::default(), Tally::default(), Tally::default(), Tally::default());
        for (i, k) in kinds.iter().enumerate() {
            match k {
                Kind::PointX => {
                    let (x, y) = (w32(&proof[i * W..(i + 1) * W]), w32(&proof[(i + 1) * W..(i + 2) * W]));
                    if x == [0u8; 32] && y == [0u8; 32] { continue; }
                    let mut m = proof.clone(); m[(i + 1) * W..(i + 2) * W].copy_from_slice(&sub(&P, &y).unwrap()); neg.add(v.verify(&vk, &pi, &m));
                    let mut m = proof.clone(); m[i * W..(i + 1) * W].copy_from_slice(&G2X); m[(i + 1) * W..(i + 2) * W].copy_from_slice(&G2Y); swap.add(v.verify(&vk, &pi, &m));
                    if let Some(a) = add(&x, &P) { let mut m = proof.clone(); m[i * W..(i + 1) * W].copy_from_slice(&a); xp.add(v.verify(&vk, &pi, &m)); }
                    if let Some(a) = add(&y, &P) { let mut m = proof.clone(); m[(i + 1) * W..(i + 2) * W].copy_from_slice(&a); yp.add(v.verify(&vk, &pi, &m)); }
                }
                Kind::Scalar => {
                    let s = w32(&proof[i * W..(i + 1) * W]);
                    let mut m = proof.clone(); m[i * W..(i + 1) * W].copy_from_slice(&add(&s, &small(1)).unwrap_or(s)); sc.add(v.verify(&vk, &pi, &m));
                    if let Some(a) = add(&s, &R) { let mut m = proof.clone(); m[i * W..(i + 1) * W].copy_from_slice(&a); scr.add(v.verify(&vk, &pi, &m)); }
                }
                _ => {}
            }
        }
        println!("X5 point negated (y -> p-y), every finite point:    {}", neg.show());
        println!("X5 point replaced by 2G, every finite point:        {}", swap.show());
        println!("X5 x + p (alias of x), where it fits in 32 bytes:   {}", xp.show());
        println!("X5 y + p (alias of y), where it fits:               {}", yp.show());
        println!("X5 scalar + 1, every scalar word:                   {}", sc.show());
        println!("X5 scalar + r (alias mod r), where it fits:         {}", scr.show());
    }
    println!("\nverifier calls: {}", v.calls);
}
