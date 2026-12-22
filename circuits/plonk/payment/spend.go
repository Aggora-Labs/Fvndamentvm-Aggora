package payment

// The per-input rules of the circuits, written ONCE (the one-input circuit calls SpendChecks once, ../payment2 twice), and the exported wrappers
// of the hash roles and of the range check that ../payment2 uses. The tree walk, the demurrage check and its hint are here too.

import (
	"math/big"

	"github.com/consensys/gnark/constraint/solver"
	"github.com/consensys/gnark/frontend"
)

// bits is the typed-integer range check: the decomposition into exactly n bits. It is the only range check in the module (no std/rangecheck:
// that adds a commitment).
func bits(a frontend.API, v frontend.Variable, n int) []frontend.Variable { return a.ToBinary(v, n) }

// Bits, HashPK and HashNote export the module's one range check and two note hash roles to ../payment2, which has no copy of either.
func Bits(a frontend.API, v frontend.Variable, n int) []frontend.Variable { return bits(a, v, n) }

// HashPK is H(TAG_PK, sk).
func HashPK(a frontend.API, sk frontend.Variable) frontend.Variable { return hashPK(a, sk) }

// HashNote is H(TAG_NOTE, pk, amount, r, stamp).
func HashNote(a frontend.API, pk, amount, r, stamp frontend.Variable) frontend.Variable {
	return hashNote(a, pk, amount, r, stamp)
}

// SpendInput is one spent note and the values its rules bind. Pk is the caller's HashPK(Sk), computed once.
type SpendInput struct {
	Pk, Sk, Amount, RIn, Stamp, Index frontend.Variable
	Path                              []frontend.Variable
	// Age and K are PRIVATE (D-837 item 1); KPath is the path of Age's leaf in the k tree, this input's own.
	Age, K          frontend.Variable
	KPath           *[KTreeDepth]frontend.Variable
	Root, Nullifier frontend.Variable
	Epoch, Owed     frontend.Variable
}

// SpendChecks asserts, for ONE input note: the spender owns it and it is in the note tree under Root; the nullifier published is
// H(TAG_NULLIFIER, Sk, commitment, RIn); Age is Epoch - Stamp; K is the frozen table's entry for Age; and Owed is the minimum integer the
// demurrage rule allows for Amount and K. It returns the note's commitment. The typed-integer range checks (amount, stamp, epoch, k, owed)
// are the caller's; the age's 13-bit check is KLookup's own.
//
// ONE WIRE EACH, which is the whole of the soundness here (DW-1882):
//   - RIn opens the commitment AND is the nullifier's blinding. Another wire in the nullifier is unlimited double spending (D-900).
//   - Age is in the age equation AND is what KLookup looks up. A lookup of another wire lets a prover claim age 0 and owe nothing.
//   - K is what KLookup found AND what the demurrage equation reads. A free K in either place chooses the rate.
//
// WHY K IS BOUNDED, now that no node check sees it (read at T7):
//  1. KLookup: (Age, K) is a leaf under the root constant, so, short of a Poseidon2 collision, K is entry Age of the frozen table and
//     Age < 8,192. Every entry is in [0, 2^64]: entry 0 is 2^64, the table never rises, and past its end it is 0.
//  2. Without relying on (1): the caller range-checks K to 128 bits and owedHolds range-checks 2^64 - K to 65 bits, so K <= 2^64 over the
//     integers. Hence amount*(2^64-K) + 2^64-1 < 2^128 and the demurrage equation cannot wrap.
func SpendChecks(a frontend.API, in *SpendInput) frontend.Variable {
	cIn := hashNote(a, in.Pk, in.Amount, in.RIn, in.Stamp)

	// Membership in the note tree, and the nullifier, over the SAME blinding wire that opens the commitment.
	a.AssertIsEqual(merkleRoot(a, cIn, in.Index, in.Path), in.Root)     // why:tree
	a.AssertIsEqual(hashNullifier(a, in.Sk, cIn, in.RIn), in.Nullifier) // why:nullifier

	// The age is the note's true age. Stamp and Epoch are below 2^32 and Age below 2^13 (KLookup), so this is exact over the integers.
	a.AssertIsEqual(a.Add(in.Stamp, in.Age), in.Epoch) // why:age

	// The table's k for that very age.
	KLookup(a, in.Age, in.K, in.KPath) // why:k_lookup

	// Demurrage at that very k: owed is the minimum integer the rule allows.
	owedHolds(a, in.Amount, in.K, in.Owed) // why:owed
	return cIn
}

// merkleRoot is the note tree's walk (REGISTRY.md section 3).
func merkleRoot(a frontend.API, leaf, index frontend.Variable, path []frontend.Variable) frontend.Variable {
	idx := bits(a, index, TreeDepth) // why:range  exactly 40 bits: the proof cannot pick its depth or alias a leaf modulo 2^40
	cur := leaf
	for i := 0; i < TreeDepth; i++ {
		left := a.Select(idx[i], path[i], cur)
		right := a.Sub(a.Add(cur, path[i]), left) // the other one, cheaper than a second Select
		cur = hashNode(a, left, right)
	}
	return cur
}

// owedHolds asserts  amount*(2^64-k) + (2^64-1) == owed*2^64 + rem,  0 <= rem < 2^64,  0 <= owed < 2^64,  k <= 2^64  (design 4.1).
func owedHolds(a frontend.API, amount, k, owed frontend.Variable) {
	rem, err := a.Compiler().NewHint(remainderHint, 1, amount, k)
	if err != nil {
		panic(err)
	}
	bits(a, rem[0], 64) // why:range
	deficit := a.Sub(scale, k)
	bits(a, deficit, 65) // why:k_bound  k <= 2^64: a k above the scale makes the deficit negative, a huge field element
	num := a.Add(a.Mul(amount, deficit), scaleM1)
	a.AssertIsEqual(num, a.Add(a.Mul(owed, scale), rem[0])) // why:owed
}

func init() { solver.RegisterHint(remainderHint) }

// remainderHint computes the Euclidean remainder of the demurrage equation. It is a HINT: nothing trusts it. The equation in owedHolds
// pins `rem` uniquely (it is range-checked to 64 bits), so a wrong hint makes the proof fail, never pass. It does not depend on the claimed
// `owed`, so a wrong `owed` makes the equation false and not the hint fail.
func remainderHint(_ *big.Int, in []*big.Int, out []*big.Int) error {
	out[0].Set(remainderFn(in[0], in[1]))
	return nil
}

// remainderFn is the honest hint. It is a variable ONLY so that a test can substitute a dishonest prover's hint.
var remainderFn = func(amount, k *big.Int) *big.Int {
	n := new(big.Int).Sub(scale, k)
	n.Mul(n, amount).Add(n, scaleM1)
	return n.Mod(n, scale) // Euclidean: non-negative even if k > 2^64 (the circuit then refuses it)
}

// SubstituteRemainderHint replaces the honest remainder hint with f and returns the function that restores it. FOR TESTS ONLY (here and in
// ../payment2). Nothing outside tests calls it.
func SubstituteRemainderHint(f func(amount, k *big.Int) *big.Int) (restore func()) {
	old := remainderFn
	remainderFn = f
	return func() { remainderFn = old }
}
