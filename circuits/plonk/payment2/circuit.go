package payment2

import (
	"agc.local/plonk/payment"
	"github.com/consensys/gnark/frontend"
)

// Circuit is the statement and witness of a payment of two notes into the notes of output slots 0 and 1. The slots have no roles and
// neither is bound to the spender's key (D-837 item 2, D-907 item 2).
//
// For EACH input it proves payment.SpendChecks: ownership, membership of the one tree root, that input's own nullifier over its own
// blinding, its own private age, the table's k for that age, and its own minimum owed. For the whole: the two nullifiers differ and the two
// leaf indices differ; value is conserved, amountA + amountB = v0 + v1 + owedA + owedB + fee, every term a u64; each output commitment is
// H(pk_i, v_i, r_i, epoch) with a FREE pk_i; the two digests; both cities are below 65,536.
//
// ONE key: both inputs are of the same Sk.
//
// THE PUBLIC INPUTS, in the order of the proof's binding (TestStory1726aPublicInputsOrder pins it):
//
//	1 Root  2 NfA  3 NfB  4 Out0  5 Out1  6 Epoch  7 CityA  8 OwedA  9 CityB  10 OwedB  11 Fee  12 Ct0  13 Ct1
type Circuit struct {
	Root  frontend.Variable `gnark:",public"`
	NfA   frontend.Variable `gnark:",public"`
	NfB   frontend.Variable `gnark:",public"`
	Out0  frontend.Variable `gnark:",public"`
	Out1  frontend.Variable `gnark:",public"`
	Epoch frontend.Variable `gnark:",public"`
	CityA frontend.Variable `gnark:",public"`
	OwedA frontend.Variable `gnark:",public"`
	CityB frontend.Variable `gnark:",public"`
	OwedB frontend.Variable `gnark:",public"`
	Fee   frontend.Variable `gnark:",public"`
	Ct0   frontend.Variable `gnark:",public"`
	Ct1   frontend.Variable `gnark:",public"`

	Sk frontend.Variable
	// The two spent notes: A then B. Each has its own amount, blinding, stamp, place in the tree, age, k and k path.
	AmountA frontend.Variable
	RInA    frontend.Variable
	StampA  frontend.Variable
	IndexA  frontend.Variable
	PathA   [TreeDepth]frontend.Variable
	AgeA    frontend.Variable
	KA      frontend.Variable
	KPathA  [KTreeDepth]frontend.Variable
	AmountB frontend.Variable
	RInB    frontend.Variable
	StampB  frontend.Variable
	IndexB  frontend.Variable
	PathB   [TreeDepth]frontend.Variable
	AgeB    frontend.Variable
	KB      frontend.Variable
	KPathB  [KTreeDepth]frontend.Variable
	// The two output notes, by slot.
	Pk0, V0, R0 frontend.Variable
	Pk1, V1, R1 frontend.Variable
	// What each output carries, by slot, and the trailer hash slot 0's digest absorbs.
	Cipher0     [CtLen]frontend.Variable
	Tag0        [TagLen]frontend.Variable
	Cipher1     [CtLen]frontend.Variable
	Tag1        [TagLen]frontend.Variable
	TrailerHash frontend.Variable
}

// Define is the constraint system.
func (c *Circuit) Define(a frontend.API) error {
	bits := payment.Bits
	// Typed integers. Each decomposition is the range check. The ages have none here: KLookup bounds each to 13 bits.
	bits(a, c.Epoch, 32)       // why:range
	bits(a, c.KA, 128)         // why:range
	bits(a, c.KB, 128)         // why:range
	bits(a, c.CityA, CityBits) // why:city
	bits(a, c.CityB, CityBits) // why:city
	bits(a, c.Fee, 64)         // why:range
	bits(a, c.OwedA, 64)       // why:range
	bits(a, c.OwedB, 64)       // why:range
	bits(a, c.AmountA, 64)     // why:range
	bits(a, c.AmountB, 64)     // why:range
	bits(a, c.V0, 64)          // why:range
	bits(a, c.V1, 64)          // why:range
	bits(a, c.StampA, 32)      // why:range
	bits(a, c.StampB, 32)      // why:range
	for i := 0; i < CtLen; i++ {
		bits(a, c.Cipher0[i], 8) // why:range
		bits(a, c.Cipher1[i], 8) // why:range
	}
	for i := 0; i < TagLen; i++ {
		bits(a, c.Tag0[i], 8) // why:range
		bits(a, c.Tag1[i], 8) // why:range
	}

	// One key, one derivation: both notes are of pk = H(TAG_PK, sk).
	pk := payment.HashPK(a, c.Sk)

	// The two inputs. Each has its OWN age, k, k path and owed.
	payment.SpendChecks(a, &payment.SpendInput{ // A
		Pk: pk, Sk: c.Sk, Amount: c.AmountA, RIn: c.RInA, Stamp: c.StampA, Index: c.IndexA, Path: c.PathA[:],
		Age: c.AgeA, K: c.KA, KPath: &c.KPathA,
		Root: c.Root, Nullifier: c.NfA, Epoch: c.Epoch, Owed: c.OwedA,
	})
	payment.SpendChecks(a, &payment.SpendInput{ // B
		Pk: pk, Sk: c.Sk, Amount: c.AmountB, RIn: c.RInB, Stamp: c.StampB, Index: c.IndexB, Path: c.PathB[:],
		Age: c.AgeB, K: c.KB, KPath: &c.KPathB,
		Root: c.Root, Nullifier: c.NfB, Epoch: c.Epoch, Owed: c.OwedB,
	})

	// The two inputs are two different notes. A different nullifier is a different commitment (the nullifier is over sk, the commitment and
	// the commitment's own r), and equal commitments at two leaves have EQUAL nullifiers, so nobody can count one note's value twice in one
	// proof, nor two copies of it (a note whose commitment is in the tree twice can be spent once, ever). The index check is the plain second
	// line: with the one tree root, equal indices already mean equal leaves.
	a.AssertIsDifferent(c.NfA, c.NfB)       // why:distinct_nullifier
	a.AssertIsDifferent(c.IndexA, c.IndexB) // why:distinct_index

	// Conservation. Every term is below 2^64: the left is below 2^65, the right below 2^67, so nothing wraps and the equality is over the
	// integers.
	a.AssertIsEqual(a.Add(c.AmountA, c.AmountB), a.Add(c.V0, c.V1, c.OwedA, c.OwedB, c.Fee)) // why:conservation

	// The outputs, stamped with the spend's epoch, each to whatever key its slot names.
	a.AssertIsEqual(payment.HashNote(a, c.Pk0, c.V0, c.R0, c.Epoch), c.Out0) // why:out0
	a.AssertIsEqual(payment.HashNote(a, c.Pk1, c.V1, c.R1, c.Epoch), c.Out1) // why:out1

	// Each output's bytes; slot 0 also the trailer hash.
	a.AssertIsEqual(payment.HashCiphertext0(a, c.Cipher0[:], c.Tag0[:], c.TrailerHash), c.Ct0) // why:digest0
	a.AssertIsEqual(payment.HashCiphertext1(a, c.Cipher1[:], c.Tag1[:]), c.Ct1)                // why:digest1
	return nil
}
