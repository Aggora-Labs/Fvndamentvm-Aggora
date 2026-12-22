// Node helper: genesis. Builds the leftmost 1,024-leaf subtree of the depth-32 note tree in
// one run: every node at levels 0..10, then the path from level 10 to the root over empty
// siblings. Same Poseidon2 as the circuit.
use std::hash::poseidon2_permutation;
fn h2(a: Field, b: Field) -> Field { poseidon2_permutation([a, b, 0, 0])[0] }
fn main(leaves: [Field; 1024]) -> pub ([Field; 2047], [Field; 23]) {
    let mut nodes = [0; 2047];            // level 0 at [0..1024), level 1 at [1024..1536), ...
    for i in 0..1024 { nodes[i] = leaves[i]; }
    let mut start = 0;
    let mut width = 1024;
    for _lvl in 0..10 {
        let next = start + width;
        for j in 0..512 {
            if j < width / 2 { nodes[next + j] = h2(nodes[start + 2 * j], nodes[start + 2 * j + 1]); }
        }
        start = next;
        width = width / 2;
    }
    let mut z = [0; 33];
    for i in 0..32 { z[i + 1] = h2(z[i], z[i]); }
    let mut up = [0; 23];                 // levels 10..32 along index 0
    up[0] = nodes[2046];
    for l in 10..32 { up[l - 9] = h2(up[l - 10], z[l]); }
    (nodes, up)
}
