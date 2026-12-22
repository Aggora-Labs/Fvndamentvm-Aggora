// Node helper: the path of hashes from a leaf to the root, with the circuit's own Poseidon2.
use std::hash::poseidon2_permutation;
fn h2(a: Field, b: Field) -> Field { poseidon2_permutation([a, b, 0, 0])[0] }
fn main(leaf: Field, index: u32, siblings: [Field; 32]) -> pub [Field; 33] {
    let mut out = [0; 33];
    out[0] = leaf;
    for i in 0..32 {
        let bit = ((index >> i) & 1) == 1;
        let (l, r) = if bit { (siblings[i], out[i]) } else { (out[i], siblings[i]) };
        out[i + 1] = h2(l, r);
    }
    out
}
