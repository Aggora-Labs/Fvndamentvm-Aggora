//! The test vectors of `circuits/plonk` (Story 14.4; the statement of Story 17.26a became the running one in Story 24.7a). Every value the Go
//! tests use comes from here:
//!
//!   * every hash, root, nullifier and ciphertext digest from the `agc-poseidon2` crate (Story 14.3),
//!   * every demurrage `k` and `owed` and every k-tree root and path from `reference/phase1-math` (the one copy of the consensus arithmetic),
//!   * every case's mutation (a case is a COMPLETE assignment, public and private, with exactly the relations it means to break broken).
//!
//! Go reads `testdata/cases.json` and `testdata/cases2.json` and computes none of it.
//!
//!     cargo run --release --locked -- json  > ../testdata/cases.json     (the one-input circuit, `cases.rs`)
//!     cargo run --release --locked -- json2 > ../testdata/cases2.json    (the two-input circuit, `cases.rs`)
//!     (`kroot` and `jsonk`: Story 17.26's table root and lookup vectors, `kroot.rs`)
//!     (`gen`: Story 18.20's generator of valid statements for the completeness runs, `gen.rs`; `gen --self-check` checks it with no Go)
//!     cargo test --release --locked
use agc_poseidon2::{hash, Field, BN254_FR_MODULUS_BE};
use num_bigint::BigUint;
use phase1_math::{owed as owed_of, KTable};

// ---- numbers ---------------------------------------------------------------------------------------------------------

fn p() -> BigUint {
    BigUint::from_bytes_be(&BN254_FR_MODULUS_BE)
}
fn u(x: u128) -> BigUint {
    BigUint::from(x)
}
fn pow2(n: u32) -> BigUint {
    BigUint::from(1u8) << n
}
/// A field element for hashing: reduced modulo p (a witness value >= p IS its residue; the hash crate refuses an unreduced one).
fn fe(x: &BigUint) -> Field {
    let r = x % p();
    let b = r.to_bytes_be();
    let mut o = [0u8; 32];
    o[32 - b.len()..].copy_from_slice(&b);
    o
}
fn from_field(f: &Field) -> BigUint {
    BigUint::from_bytes_be(f)
}
fn hx(x: &BigUint) -> String {
    format!("0x{:064x}", x)
}
fn dec(x: &BigUint) -> String {
    x.to_string()
}
fn hex_bytes(b: &[u8]) -> String {
    b.iter().map(|x| format!("{x:02x}")).collect()
}
fn addm(x: &BigUint, d: i64) -> BigUint {
    let m = p();
    if d >= 0 {
        (x + BigUint::from(d as u64)) % m
    } else {
        (x + &m - BigUint::from((-d) as u64) % &m) % m
    }
}

// ---- the hash roles the vectors need (the sponge of poseidon2/; the roles of the new statement are in cases.rs) ---------

fn tag(s: &str) -> BigUint {
    BigUint::from_bytes_be(s.as_bytes())
}
fn h(inputs: &[&BigUint]) -> BigUint {
    let v: Vec<Field> = inputs.iter().map(|x| fe(x)).collect();
    from_field(&hash(&v).expect("canonical after fe()"))
}
fn h_pk(sk: &BigUint) -> BigUint {
    h(&[&tag("AGC/v1/pk"), sk])
}
fn h_note(pk: &BigUint, amount: &BigUint, r: &BigUint, stamp: &BigUint) -> BigUint {
    h(&[&tag("AGC/v1/note"), pk, amount, r, stamp])
}
fn h_node(l: &BigUint, r: &BigUint) -> BigUint {
    h(&[&tag("AGC/v1/node"), l, r])
}
fn up(leaf: &BigUint, index: &BigUint, path: &[BigUint]) -> BigUint {
    let mut cur = leaf.clone();
    for (i, s) in path.iter().enumerate() {
        cur = if index.bit(i as u64) { h_node(s, &cur) } else { h_node(&cur, s) };
    }
    cur
}

// ---- the layout ---------------------------------------------------------------------------------------------------------------

const DEPTH: usize = 40;
const CT: usize = 40;

fn k_table() -> &'static KTable {
    use std::sync::OnceLock;
    static T: OnceLock<KTable> = OnceLock::new();
    T.get_or_init(KTable::frozen)
}
fn k_of(age: u32) -> u128 {
    k_table().k(age)
}
/// The honest `owed` from reference/phase1-math, for an amount below 2^64 and k <= 2^64.
fn owed_honest(amount: &BigUint, k: &BigUint) -> BigUint {
    let a: u128 = amount.try_into().expect("amount < 2^128");
    let kk: u128 = k.try_into().expect("k < 2^128");
    u(owed_of(a, kk))
}

struct Rng(u64);
impl Rng {
    fn next(&mut self) -> u64 {
        self.0 = self.0.wrapping_add(0x9E37_79B9_7F4A_7C15);
        let mut z = self.0;
        z = (z ^ (z >> 30)).wrapping_mul(0xBF58_476D_1CE4_E5B9);
        z = (z ^ (z >> 27)).wrapping_mul(0x94D0_49BB_1331_11EB);
        z ^ (z >> 31)
    }
    /// A field element below 2^248.
    fn field(&mut self) -> BigUint {
        let mut b = [0u8; 31];
        for c in b.chunks_mut(8) {
            let r = self.next().to_be_bytes();
            let n = c.len();
            c.copy_from_slice(&r[..n]);
        }
        BigUint::from_bytes_be(&b)
    }
}

fn bytes_seed(n: usize, seed: usize) -> Vec<u8> {
    (0..n).map(|i| ((i * 7 + seed) % 256) as u8).collect()
}

const COIN: u128 = 1_000_000_000;
const MAX64: u128 = u64::MAX as u128;

/// A JSON string body: quote, backslash and control characters escaped (the strings come from this file, but the output must stay valid JSON if one changes).
fn esc(s: &str) -> String {
    let mut o = String::with_capacity(s.len());
    for c in s.chars() {
        match c {
            '"' => o.push_str("\\\""),
            '\\' => o.push_str("\\\\"),
            '\n' => o.push_str("\\n"),
            '\r' => o.push_str("\\r"),
            '\t' => o.push_str("\\t"),
            c if (c as u32) < 0x20 => o.push_str(&format!("\\u{:04x}", c as u32)),
            c => o.push(c),
        }
    }
    o
}

fn tree_vectors() -> String {
    // the empty-tree chain and the path convention (README section 3.3, tests.nr)
    let mut z = u(0);
    let mut chain = vec![];
    for _ in 0..DEPTH {
        z = h_node(&z, &z);
        chain.push(format!("\"{}\"", hx(&z)));
    }
    let path: Vec<BigUint> = (0..DEPTH as u128).map(|i| u(1000 + i)).collect();
    let root = up(&u(42), &u(12345), &path);
    format!(
        "{{\"empty_chain\":[{}],\"convention\":{{\"leaf\":\"{}\",\"index\":\"12345\",\"path\":[{}],\"root\":\"{}\"}}}}",
        chain.join(","),
        hx(&u(42)),
        path.iter().map(|x| format!("\"{}\"", hx(x))).collect::<Vec<_>>().join(","),
        hx(&root)
    )
}

fn main() {
    let a: Vec<String> = std::env::args().collect();
    match a.get(1).map(String::as_str) {
        Some("json") => print!("{}", cases::json_one()),
        Some("json2") => print!("{}", cases::json_two()),
        Some("kroot") => print!("{}", kroot::go_file()),
        Some("jsonk") => print!("{}", kroot::json_file()),
        Some("gen") => std::process::exit(cases::generator::run(&a[2..])),
        _ => {
            eprintln!("usage: agc-plonk-vectors json | json2 | kroot | jsonk | gen");
            std::process::exit(2);
        }
    }
}

mod cases;
mod kroot;

#[cfg(test)]
mod tests;
