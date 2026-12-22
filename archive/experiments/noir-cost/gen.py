import os, sys
B = int(sys.argv[1]); d = f"b{B}"
os.makedirs(f"{d}/src", exist_ok=True)
open(f"{d}/Nargo.toml","w").write(f'[package]\nname = "l2_batch_b{B}"\ntype = "bin"\nauthors = [""]\n\n[dependencies]\n')
open(f"{d}/src/main.nr","w").write('''// L2 batch prover benchmark, Noir port of archive/experiments/aleo-l2-cost/prover/circuit/gen.py (Leo).
// Per payment: ownership, input note commitment, depth-32 Merkle membership, nullifier,
// demurrage owed from a public k (D-6), value conservation, two output notes.
// NOT the AGC design. A cost probe shaped like a note-based private payment.
use std::hash::poseidon2_permutation;

global SCALE: u128 = 18446744073709551616;
global B: u32 = %d;

fn h1(a: Field) -> Field { poseidon2_permutation([a, 0, 0, 0])[0] }
fn h2(a: Field, b: Field) -> Field { poseidon2_permutation([a, b, 0, 0])[0] }
fn h4(a: Field, b: Field, c: Field, d: Field) -> Field {
    let s = poseidon2_permutation([a, b, c, 0]);
    poseidon2_permutation([s[0] + d, s[1], s[2], s[3]])[0]
}

struct Payment {
    sk: Field, v_in: u64, r_in: Field, stamp: u32,
    path: [Field; 32], index: u32,
    k: u128, to_pk: Field, v_out: u64, r_out: Field, r_chg: Field,
}

fn main(batch: [Payment; B]) -> pub [[Field; 5]; B] {
    let mut out = [[0; 5]; B];
    for j in 0..B {
        let p = batch[j];
        let pk = h1(p.sk);
        let c_in = h4(pk, p.v_in as Field, p.r_in, p.stamp as Field);
        let mut cur = c_in;
        for i in 0..32 {
            let bit = ((p.index >> i) & 1) == 1;
            let (l, r) = if bit { (p.path[i], cur) } else { (cur, p.path[i]) };
            cur = h2(l, r);
        }
        let nul = h2(p.sk, c_in);
        let a = p.v_in as u128;
        let owed = (a * (SCALE - p.k) + SCALE - 1) / SCALE;
        let chg = a - owed - (p.v_out as u128);
        let c_out = h4(p.to_pk, p.v_out as Field, p.r_out, 0);
        let c_chg = h4(pk, chg as Field, p.r_chg, 0);
        out[j] = [cur, nul, c_out, c_chg, owed as Field];
    }
    out
}
''' % B)
path = ", ".join(f'"{1000+i}"' for i in range(32))
one = f'''[[batch]]
sk = "42"
v_in = "1000000000"
r_in = "7"
stamp = "3"
path = [{path}]
index = "12345"
k = "17369874933117515515"
to_pk = "99"
v_out = "500000000"
r_out = "11"
r_chg = "13"
'''
open(f"{d}/Prover.toml","w").write("\n".join([one]*B))
