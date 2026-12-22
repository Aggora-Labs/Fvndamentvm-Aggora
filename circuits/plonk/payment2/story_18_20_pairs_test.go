package payment2

import (
	"errors"
	"math/big"
	"testing"

	"github.com/consensys/gnark-crypto/ecc"
	bn254cs "github.com/consensys/gnark/constraint/bn254"
)

// Story 18.20 criterion 1b, two inputs: the survivor 'k <= 2^65 (the bound weakened)' of ../mutants2_v2.py is masked by the 128-bit check on
// KA, which the lookup masks in turn; no vector case reaches past both. This witness separates it (the other survivors' pairs are killed by
// vector cases, and the owed pair by TestStory1726aTheOwedSplitIsRefused). A refusal is an unsatisfied constraint, never another error (R1).

// TestStory1820ADeficitAbove2To65IsRefused: k_a = p - 2^64 - 1 on input A's zero note makes A's deficit 2^65 + 1, which fits 66 bits and not
// 65; a zero note owes 0 at any k. Refused by the lookup, by the 128-bit check on KA and, with both removed, by the 65-bit bound; only the
// pair 'the deficit bound weakened to 66 bits, with the range check on KA and the k lookup removed' accepts it.
func TestStory1820ADeficitAbove2To65IsRefused(t *testing.T) {
	ccs, v := setup(t)
	c := byName(t, v, "k_a_is_p_minus_1")
	if num(c.W.AmountA).Sign() != 0 || num(c.W.OwedA).Sign() != 0 {
		t.Fatal("k_a_is_p_minus_1 no longer has a zero note as input A: this test needs one (it owes 0 at any k)")
	}
	p := ecc.BN254.ScalarField()
	scale := new(big.Int).Lsh(big.NewInt(1), 64)
	k := new(big.Int).Sub(p, new(big.Int).Add(scale, big.NewInt(1)))
	deficit := new(big.Int).Sub(scale, k)
	deficit.Mod(deficit, p)
	if want := new(big.Int).Add(new(big.Int).Lsh(big.NewInt(1), 65), big.NewInt(1)); deficit.Cmp(want) != 0 {
		t.Fatalf("the deficit is %s, want 2^65 + 1", deficit)
	}
	a := c.W.Assignment()
	a.KA = k
	err := solveAssignment(t, ccs, a)
	var unsat *bn254cs.UnsatisfiedConstraintError
	if !errors.As(err, &unsat) {
		t.Fatalf("k_a = p - 2^64 - 1 on a zero note: got %v, want an unsatisfied constraint (R1)", err)
	}
	t.Logf("refused at constraint %d", unsat.CID)
}
