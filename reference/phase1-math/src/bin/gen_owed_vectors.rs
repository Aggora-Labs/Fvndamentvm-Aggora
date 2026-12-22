//! Writes the `owed` test vectors for the payment circuit (Story 2.4) as CSV: `amount,age,k,owed`.
//!
//! ```
//! cargo run --release --bin gen_owed_vectors > owed_vectors.csv
//! ```
//!
//! **Every number here comes from this crate and never from the circuit**: `k` is the frozen table's entry for
//! `age` and `owed` is `phase1_math::owed`, the one copy of the consensus rule (NFR4). The circuit's harness
//! (`circuits/payment/harness`, `tests/vectors.rs`) feeds these to the circuit and requires it to agree.
//!
//! The set is deterministic (a fixed seed, splitmix64, no dependency) and at least 10,000 rows:
//! * **every age** `0..=7909`, one amount each, drawn so that amounts of every bit length appear, from 0 to 2^64 − 1;
//! * a **boundary block**: amounts around 0, 1, one coin, 2^63 and 2^64 − 1 against the ages that matter (0, 1, the
//!   12th and 240th epochs, the last entries of the table, and past its end);
//! * 2,500 **random** `(amount, age)` pairs, ages up to and beyond the table's end.
//!
//! Each row is re-checked here against the consensus inequality itself, with checked integers: `owed · 2^64` is at
//! least `amount · (2^64 − k)`, and `owed − 1` is not. A generator that wrote a wrong `owed` would stop, not write it.

use phase1_math::{owed, KTable, SCALE};
use std::io::Write;

struct Rng(u64);
impl Rng {
    fn next(&mut self) -> u64 {
        self.0 = self.0.wrapping_add(0x9E37_79B9_7F4A_7C15);
        let mut z = self.0;
        z = (z ^ (z >> 30)).wrapping_mul(0xBF58_476D_1CE4_E5B9);
        z = (z ^ (z >> 27)).wrapping_mul(0x94D0_49BB_1331_11EB);
        z ^ (z >> 31)
    }
    /// An amount whose bit length is uniform over 0..=64, so small, typical and enormous notes all appear.
    fn amount(&mut self) -> u64 {
        let bits = self.next() % 65;
        if bits == 0 {
            0
        } else {
            self.next() >> (64 - bits)
        }
    }
}

const SEED: u64 = 20260927;
const RANDOM_PAIRS: usize = 2500;

fn main() {
    let table = KTable::frozen();
    let last = (table.len() - 1) as u32; // 7,909: the first age at which k is 0
    let mut rng = Rng(SEED);
    let mut rows: Vec<(u64, u32)> = Vec::new();

    for age in 0..=last {
        rows.push((rng.amount(), age));
    }

    let coin = 1_000_000_000u64;
    let amounts = [0, 1, 2, 3, coin - 1, coin, 1000 * coin, 1 << 63, u64::MAX - 1, u64::MAX];
    let ages = [0, 1, 2, 11, 12, 13, 239, 240, last - 1, last, last + 1, 100_000, u32::MAX];
    for &a in &amounts {
        for &n in &ages {
            rows.push((a, n));
        }
    }

    for _ in 0..RANDOM_PAIRS {
        let age = if rng.next() % 20 == 0 { (rng.next() % 1_000_000) as u32 } else { (rng.next() % (last as u64 + 200)) as u32 };
        rows.push((rng.amount(), age));
    }

    let out = std::io::stdout();
    let mut out = std::io::BufWriter::new(out.lock());
    writeln!(out, "amount,age,k,owed").unwrap();
    for &(amount, age) in &rows {
        let k = table.k(age);
        let o = owed(amount as u128, k);
        // The consensus inequality, checked with the integers it is stated in.
        let deficit = SCALE - k;
        let need = (amount as u128).checked_mul(deficit).expect("amount * deficit fits u128 for a u64 amount");
        assert!(o.checked_mul(SCALE).expect("owed * 2^64 fits") >= need, "owed is too small for {amount} at age {age}");
        assert!(o == 0 || (o - 1) * SCALE < need, "owed is not the minimum for {amount} at age {age}");
        assert!(o <= amount as u128, "owed exceeds the amount");
        writeln!(out, "{amount},{age},{k},{o}").unwrap();
    }
    eprintln!("wrote {} vectors (ages 0..={last} once each, {} boundary, {RANDOM_PAIRS} random)", rows.len(), amounts.len() * ages.len());
}
