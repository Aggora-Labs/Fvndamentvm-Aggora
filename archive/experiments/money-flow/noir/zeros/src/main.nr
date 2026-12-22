// Node/wallet setup helper, using the circuit's own Poseidon2:
//  - the empty-subtree hashes Z[0] = 0, Z[i+1] = h2(Z[i], Z[i]);
//  - each wallet's public key pk = h1(sk);
//  - each wallet's genesis note commitment h4(pk, 1,000 AGC, r, stamp 0).
use std::hash::poseidon2_permutation;
global A0: Field = 1000000000000;
fn h1(a: Field) -> Field { poseidon2_permutation([a, 0, 0, 0])[0] }
fn h2(a: Field, b: Field) -> Field { poseidon2_permutation([a, b, 0, 0])[0] }
fn h4(a: Field, b: Field, c: Field, d: Field) -> Field {
    let s = poseidon2_permutation([a, b, c, 0]);
    poseidon2_permutation([s[0] + d, s[1], s[2], s[3]])[0]
}
fn main(sks: [Field; 1000], rs: [Field; 1000]) -> pub ([Field; 33], [Field; 1000], [Field; 1000]) {
    let mut z = [0; 33];
    for i in 0..32 { z[i + 1] = h2(z[i], z[i]); }
    let mut pks = [0; 1000];
    let mut cs = [0; 1000];
    for i in 0..1000 { pks[i] = h1(sks[i]); cs[i] = h4(pks[i], A0, rs[i], 0); }
    (z, pks, cs)
}
