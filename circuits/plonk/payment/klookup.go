package payment

import "github.com/consensys/gnark/frontend"

// Story 17.26 (D-828, D-837 item 1, D-904) `[CANDIDATE]`: the lookup of k(age) in the frozen table, for a circuit in which the age is
// private. NO RUNNING CIRCUIT CALLS IT (the new circuits are Story 17.26a's, the cutover Story 24.7a's), and nothing here clears I-9.
//
// The table is a depth-13 Merkle tree (REGISTRY.md section 8) whose root, kRootHex (kroot_gen.go, written by Rust), is a constant of the
// circuit and not a public input. It is a Merkle path and never a logarithmic-derivative lookup, which would add a commitment (D-837 item 1).

// KTreeDepth is the depth of the k tree (reference/phase1-math K_TREE_DEPTH): 8,192 leaves, so the largest provable age is 8,191.
const KTreeDepth = 13

// KLookup asserts that k is the frozen table's entry for age. `path` is the 13 siblings of the age's leaf, bottom first. The age is
// range-checked to 13 bits here, and those bits choose the side at each level: there is one decomposition and no other index.
//
// The caller's duties, once per input: `age` is the SAME wire that the note's age is checked with (`stamp + age == epoch`), and `k` the
// SAME wire that the demurrage equation reads. A lookup of any other wire proves nothing about the spend.
func KLookup(a frontend.API, age, k frontend.Variable, path *[KTreeDepth]frontend.Variable) {
	a.AssertIsEqual(kRootFrom(a, age, k, path), hexInt(kRootHex)) // why:k_root
}

// kRootFrom is the root that the leaf (age, k) reaches along `path`: bit i of the age is 1 when the node is the RIGHT child at level i.
func kRootFrom(a frontend.API, age, k frontend.Variable, path *[KTreeDepth]frontend.Variable) frontend.Variable {
	idx := bits(a, age, KTreeDepth) // why:k_age  exactly 13 bits: the range check of the age AND the path
	cur := hashKLeaf(a, age, k)
	for i := 0; i < KTreeDepth; i++ {
		left := a.Select(idx[i], path[i], cur)
		right := a.Sub(a.Add(cur, path[i]), left)
		cur = hashKNode(a, left, right)
	}
	return cur
}
