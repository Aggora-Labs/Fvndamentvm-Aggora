//! Story 16.9 (T6): **how often does a published `(owed, age)` pin an amount?** `[CANDIDATE]`, a measurement, not a ruling: K-2 and I-7 stay as accepted.
//!
//! A spend publishes `(city, owed, age)` (`docs/design.md` §4). `owed` is the consensus function `owed(amount, k(age))`: the MINIMUM integer `o` with
//! `o * 2^64 >= amount * (2^64 - k(age))` (`phase1_math::owed`), monotone in `amount`. So a published `o` is consistent with an interval of amounts
//! `[lo, hi]`, and the interval's width in base units says how well the pair pins the amount:
//!
//! * **"pins"** is defined here, and only here, as an interval **narrower than 0.01 AGC** (10,000,000 base units, `PIN_BELOW`).
//! * The interval is found by exact integer arithmetic and then CHECKED against `phase1_math::owed` at both ends and just outside them.
//!
//! `k` is the frozen table (`reference/phase1-math/k_table.bin`, read through `KTable::from_le_bytes`; the program refuses a file whose length is not
//! the table's 7,910 entries). Nothing here is a float except the printed fractions, which are never an input.
//!
//! ```text
//! cargo run --release                          # (a) the model table
//! cargo run --release -- tuples.csv            # (a) and (b): `owed,age,source` rows (see collect_tuples.py)
//! ```
use phase1_math::{absorbing_epoch, owed, KTable, SCALE};

/// 0.01 AGC in base units (`COIN` = 1e9).
const PIN_BELOW: u128 = 10_000_000;
const COIN: u128 = 1_000_000_000;

/// The amounts that give published `o` at age `n` (`k` = `k(n)`): `[lo, hi]`, or `None` when none does (`o` is not a value `owed` takes) or `o` is 0
/// (age 0: every amount owes 0, so the interval is unbounded and nothing is pinned).
fn interval(o: u128, k: u128) -> Option<(u128, u128)> {
    let d = SCALE - k; // the fraction owed, times 2^64
    if o == 0 || d == 0 {
        return None;
    }
    // owed(a) = ceil(a d / S) = o  <=>  (o-1) S < a d <= o S.
    let lo = ((o - 1).checked_mul(SCALE)? / d) + 1;
    let hi = o.checked_mul(SCALE)? / d;
    if lo > hi {
        return None;
    }
    // Checked against the consensus function, never trusted: both ends owe `o`, and the neighbours outside do not.
    assert_eq!(owed(lo, k), o);
    assert_eq!(owed(hi, k), o);
    assert!(lo == 0 || owed(lo - 1, k) < o);
    assert!(owed(hi + 1, k) > o);
    Some((lo, hi))
}

fn table() -> KTable {
    let bytes = std::fs::read(concat!(env!("CARGO_MANIFEST_DIR"), "/../../reference/phase1-math/k_table.bin")).expect("k_table.bin");
    let t = KTable::from_le_bytes(&bytes).expect("a k table");
    assert_eq!(t.len() as u32, absorbing_epoch() + 1, "the frozen table has an entry for every age up to the absorbing epoch");
    t
}

fn agc(base: u128) -> String {
    format!("{}.{:09}", base / COIN, base % COIN)
}

fn main() {
    let t = table();
    println!("(a) MODEL: the amounts one published `owed` is consistent with, by age and amount (frozen k table, exact integers)");
    println!("    'pins' = the interval of consistent amounts is narrower than 0.01 AGC ({PIN_BELOW} base units)");
    println!("{:>6} {:>22} {:>26} {:>10} {:>12} {:>7}", "age", "amount (AGC)", "owed (base units)", "width bu", "width/amt", "pins?");
    let amounts: [u128; 7] = [COIN / 1000, COIN / 100, COIN, 100 * COIN, 10_000 * COIN, 100_000 * COIN, 1_000_000 * COIN];
    let mut pinned_cells = 0;
    let mut cells = 0;
    for age in [0u32, 1, 2, 10, 100, 1_000, 7_909] {
        let k = t.k(age);
        for &a in &amounts {
            let o = owed(a, k);
            cells += 1;
            match interval(o, k) {
                Some((lo, hi)) => {
                    let w = hi - lo + 1;
                    assert!(lo <= a && a <= hi);
                    let pins = w < PIN_BELOW;
                    pinned_cells += usize::from(pins);
                    println!("{age:>6} {:>22} {o:>26} {w:>10} {:>12.3e} {:>7}", agc(a), w as f64 / a as f64, if pins { "yes" } else { "NO" });
                },
                None => {
                    println!("{age:>6} {:>22} {o:>26} {:>10} {:>12} {:>7}", agc(a), "unbounded", "-", "NO");
                },
            }
        }
    }
    println!("    cells that pin: {pinned_cells} of {cells} (the only unbounded ones are age 0, where owed is 0 whatever the amount)");
    // The widest interval over ages 1..=absorbing: where the fraction owed is smallest (age 1).
    let mut widest = (0u32, 0u128);
    for age in 1..=absorbing_epoch() {
        let d = SCALE - t.k(age);
        let w = SCALE.div_ceil(d); // at most this many amounts share an owed value
        if w > widest.1 {
            widest = (age, w);
        }
    }
    println!("    the widest interval at ANY age 1..={}: at most {} base units wide (age {}): {} AGC", absorbing_epoch(), widest.1, widest.0, agc(widest.1));

    if let Some(path) = std::env::args().nth(1) {
        println!("\n(b) TRAFFIC: published (owed, age) tuples read from {path}");
        let text = std::fs::read_to_string(&path).expect("the tuples file");
        let (mut total, mut pinned, mut skipped_age0, mut inconsistent) = (0usize, 0usize, 0usize, 0usize);
        for line in text.lines().filter(|l| !l.trim().is_empty() && !l.starts_with("owed")) {
            let mut f = line.split(',');
            let o: u128 = f.next().and_then(|x| x.trim().parse().ok()).expect("owed");
            let age: u32 = f.next().and_then(|x| x.trim().parse().ok()).expect("age");
            total += 1;
            if age == 0 {
                skipped_age0 += 1;
                continue;
            }
            match interval(o, t.k(age)) {
                Some((lo, hi)) if hi - lo + 1 < PIN_BELOW => pinned += 1,
                Some(_) => {},
                None => inconsistent += 1, // an `owed` the function never takes at this age (a recording that is not a spend's pair)
            }
        }
        println!("    tuples: {total}; pinned (interval < 0.01 AGC): {pinned}; age 0 (nothing pinned): {skipped_age0}; not a value owed() takes at that age: {inconsistent}");
        println!("    DENOMINATOR: {total} tuples recorded on the PRIVATE ten-node network by the orchestrator's own legs (a handful of scripted spends); no claim about mainnet usage.");
    } else {
        println!("\n(b) TRAFFIC: NOT MEASURED ON TRAFFIC (no tuples file given)");
    }
}
