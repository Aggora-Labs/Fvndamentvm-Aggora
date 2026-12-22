//! Shared by the tests: the synthetic proof (no corpus needed) and the oracle's corpus reader.
#![allow(dead_code)]

use ark_bn254::{Fq, Fr, G1Affine};
use ark_ec::{AffineRepr, CurveGroup};
use ark_ff::{BigInteger, PrimeField};
use agc_plonk_verifier::{Proof, VerifyingKey, POINT_OFFSETS, SCALAR_OFFSETS};
use std::path::PathBuf;

pub const PINNED_PAYMENT_VK_SHA256: &str = "f23f200e3df0ded05bce82ce54acdc04d821581779b948773cf846333a70ae2f";

/// A proof whose nine points are distinct multiples of the generator and whose scalars are small: it parses, and verifies nothing.
pub fn synthetic_proof() -> [u8; 512] {
    let pt = |k: u64| (G1Affine::generator() * Fr::from(k + 1)).into_affine();
    let p = Proof {
        lro: [pt(1), pt(2), pt(3)],
        z: pt(4),
        h: [pt(5), pt(6), pt(7)],
        batched_h: pt(8),
        claimed: [Fr::from(11u64), Fr::from(12u64), Fr::from(13u64), Fr::from(14u64), Fr::from(15u64), Fr::from(16u64)],
        shifted_h: pt(9),
        shifted_claimed: Fr::from(17u64),
    };
    p.to_bytes()
}

pub fn fq_modulus_be() -> [u8; 32] {
    let mut out = [0u8; 32];
    out.copy_from_slice(&Fq::MODULUS.to_bytes_be());
    out
}

pub fn fr_modulus_be() -> [u8; 32] {
    let mut out = [0u8; 32];
    out.copy_from_slice(&Fr::MODULUS.to_bytes_be());
    out
}

/// A small x with no square root of x^3 + 3: a point off the curve.
pub fn off_curve_x() -> [u8; 32] {
    use ark_ff::Field;
    let mut k = 1u64;
    loop {
        let x = Fq::from(k);
        if (x.square() * x + Fq::from(3u64)).sqrt().is_none() {
            let mut out = [0u8; 32];
            out.copy_from_slice(&x.into_bigint().to_bytes_be());
            return out;
        }
        k += 1;
    }
}

pub fn point_offset(slot: usize) -> usize {
    POINT_OFFSETS[slot]
}
pub fn scalar_offset(slot: usize) -> usize {
    SCALAR_OFFSETS[slot]
}

// ---- the corpus ----------------------------------------------------------------------------------------------------------------------

pub fn corpus_dir() -> PathBuf {
    match std::env::var_os("AGC_PLONK_CORPUS") {
        Some(p) => PathBuf::from(p),
        None => PathBuf::from(env!("CARGO_MANIFEST_DIR")).join("corpus"),
    }
}

pub fn hex_decode(s: &str) -> Vec<u8> {
    assert!(s.len() % 2 == 0, "odd hex length");
    (0..s.len() / 2).map(|i| u8::from_str_radix(&s[2 * i..2 * i + 2], 16).expect("hex")).collect()
}

pub fn hex_encode(b: &[u8]) -> String {
    b.iter().map(|x| format!("{x:02x}")).collect()
}

pub struct Honest {
    pub name: String,
    pub proof: Vec<u8>,
    pub inputs: Vec<[u8; 32]>,
    pub proof_flips: Vec<u8>,
    pub input_flips: Vec<u8>,
}

pub struct Case {
    pub id: String,
    pub gnark_accepts: bool,
    pub asym: Option<String>,
    pub key: String,
    pub proof: Vec<u8>,
    pub inputs: Vec<[u8; 32]>,
}

pub struct Corpus {
    pub vk_main: Vec<u8>,
    pub vk_main_sha256: String,
    pub vk_toy: Vec<u8>,
    pub vk_toy_sha256: String,
    pub honest: Vec<Honest>,
    pub cases: Vec<Case>,
}

fn inputs_of(s: &str) -> Vec<[u8; 32]> {
    if s == "-" {
        return vec![];
    }
    s.split(',')
        .map(|h| {
            let b = hex_decode(h);
            let mut a = [0u8; 32];
            assert_eq!(b.len(), 32, "an input is 32 bytes");
            a.copy_from_slice(&b);
            a
        })
        .collect()
}

pub fn load_corpus() -> Corpus {
    let dir = corpus_dir();
    let text = std::fs::read_to_string(dir.join("corpus.txt")).unwrap_or_else(|e| {
        panic!(
            "prerequisite missing: {}/corpus.txt ({e}). Make it with: \
             (cd circuits/plonk && go run -mod=vendor ./cmd/agc-plonk setup -out $SCRATCH/keys && \
             go run -mod=vendor ./cmd/agc-plonk-oracle corpus -keys $SCRATCH/keys -out ../../plonk-verifier/corpus); see plonk-verifier/README.md",
            dir.display()
        )
    });
    let mut c = Corpus { vk_main: vec![], vk_main_sha256: String::new(), vk_toy: vec![], vk_toy_sha256: String::new(), honest: vec![], cases: vec![] };
    for line in text.lines() {
        if line.starts_with('#') || line.trim().is_empty() {
            continue;
        }
        let f: Vec<&str> = line.split_whitespace().collect();
        match f[0] {
            "vk" => {
                let bytes = std::fs::read(dir.join(f[2])).expect("vk file");
                if f[1] == "main" {
                    c.vk_main = bytes;
                    c.vk_main_sha256 = f[3].to_string();
                } else {
                    c.vk_toy = bytes;
                    c.vk_toy_sha256 = f[3].to_string();
                }
            }
            "honest" => c.honest.push(Honest {
                name: f[1].to_string(),
                proof: hex_decode(f[2]),
                inputs: inputs_of(f[3]),
                proof_flips: f[4].as_bytes().to_vec(),
                input_flips: f[5].as_bytes().to_vec(),
            }),
            "case" => c.cases.push(Case {
                id: f[1].to_string(),
                gnark_accepts: f[2] == "accept",
                asym: if f[3] == "-" { None } else { Some(f[3].to_string()) },
                key: f[4].to_string(),
                proof: if f[5] == "-" { vec![] } else { hex_decode(f[5]) },
                inputs: inputs_of(f[6]),
            }),
            other => panic!("unknown corpus record {other}"),
        }
    }
    c
}

pub fn main_vk(c: &Corpus) -> VerifyingKey {
    VerifyingKey::from_bytes(&c.vk_main).expect("the payment key parses")
}

pub fn flip(b: &[u8], i: usize) -> Vec<u8> {
    let mut c = b.to_vec();
    c[i / 8] ^= 0x80 >> (i % 8);
    c
}

/// xorshift64*: fixed seeds, no dependency.
pub struct Rng(pub u64);
impl Rng {
    pub fn next(&mut self) -> u64 {
        let mut x = self.0;
        x ^= x >> 12;
        x ^= x << 25;
        x ^= x >> 27;
        self.0 = x;
        x.wrapping_mul(0x2545F4914F6CDD1D)
    }
    pub fn below(&mut self, n: u64) -> u64 {
        self.next() % n
    }
    pub fn fill(&mut self, b: &mut [u8]) {
        for x in b.iter_mut() {
            *x = self.next() as u8;
        }
    }
}
