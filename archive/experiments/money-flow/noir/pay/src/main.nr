// AGC test chain — one private payment (archive/experiments/money-flow/RULES.md).
// Proves: the spender owns a note in the note tree; its nullifier; demurrage owed from the
// PUBLIC k for the PUBLIC age (docs/design.md §4.1); value conservation; two new notes.
// PUBLIC: root, epoch, k, age, city  ->  nullifier, recipient note, change note, owed.
// PRIVATE: the key, every amount, which note is spent, and who is paid.
use std::hash::poseidon2_permutation;

global SCALE: u128 = 18446744073709551616;

fn h1(a: Field) -> Field { poseidon2_permutation([a, 0, 0, 0])[0] }
fn h2(a: Field, b: Field) -> Field { poseidon2_permutation([a, b, 0, 0])[0] }
fn h4(a: Field, b: Field, c: Field, d: Field) -> Field {
    let s = poseidon2_permutation([a, b, c, 0]);
    poseidon2_permutation([s[0] + d, s[1], s[2], s[3]])[0]
}

fn main(
    root: pub Field, epoch: pub u32, k: pub u128, age: pub u32, city: pub u32,
    sk: Field, amount: u64, r_in: Field, stamp: u32, path: [Field; 32], index: u32,
    to_pk: Field, v: u64, r_to: Field, r_chg: Field,
) -> pub [Field; 4] {
    assert(city < 34100);                               // the frozen roster (D-9)
    assert(stamp < epoch);
    assert(age == epoch - stamp);                       // the published age is the note's true age
    let pk = h1(sk);                                    // ownership
    let c_in = h4(pk, amount as Field, r_in, stamp as Field);
    let mut cur = c_in;                                 // membership in the note tree
    for i in 0..32 {
        let bit = ((index >> i) & 1) == 1;
        let (l, r) = if bit { (path[i], cur) } else { (cur, path[i]) };
        cur = h2(l, r);
    }
    assert(cur == root);
    let nul = h2(sk, c_in);                             // spent once
    let a = amount as u128;
    let owed = (a * (SCALE - k) + SCALE - 1) / SCALE;   // the MINIMUM owed (ceiling)
    assert(owed + (v as u128) <= a);
    let change = a - owed - (v as u128);                // conservation
    let c_to = h4(to_pk, v as Field, r_to, epoch as Field);
    let c_chg = h4(pk, change as Field, r_chg, epoch as Field);
    [nul, c_to, c_chg, owed as Field]
}
