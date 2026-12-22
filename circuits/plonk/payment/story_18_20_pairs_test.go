package payment

import (
	"errors"
	"math/big"
	"testing"

	"github.com/consensys/gnark-crypto/ecc"
	bn254cs "github.com/consensys/gnark/constraint/bn254"
)

// Story 18.20 criterion 1b: two survivors of ../mutants_v2.py are masked by another assertion that no vector case can get past (a dishonest
// remainder; a k far above any table entry). These are the witnesses that separate them: each is refused by the real circuit and by each
// half of its pair mutant alone, and accepted by the pair, so the survivor's redundancy is exactly the one its argument names. A refusal is
// an unsatisfied constraint, never another error (R1).

func pairRefused(t *testing.T, err error, what string) {
	t.Helper()
	var unsat *bn254cs.UnsatisfiedConstraintError
	if !errors.As(err, &unsat) {
		t.Fatalf("%s: got %v, want an unsatisfied constraint (R1)", what, err)
	}
	t.Logf("%s: refused at constraint %d", what, unsat.CID)
}

// TestStory1820AnOwedOfAnotherRemainderIsRefused: a prover whose remainder hint answers r + 1 (still below 2^64) makes the demurrage
// equation hold only for owed' = owed - 2^-64 mod p, a field element above 2^64. The 64-bit check on Owed refuses it, and so does
// conservation (amount = v0 + v1 + owed' + fee cannot hold with every other term a u64): the pair 'range check on Owed removed, with
// conservation removed' accepts it, and each half alone does not.
func TestStory1820AnOwedOfAnotherRemainderIsRefused(t *testing.T) {
	ccs, v := setup(t)
	w := &byName(t, v, "valid").W
	if err := solve(t, ccs, w); err != nil {
		t.Fatalf("control: the valid case is refused: %v", err)
	}
	p := ecc.BN254.ScalarField()
	amount, k := num(w.Amount), num(w.K)
	honest := remainderFn(amount, k)
	forged := new(big.Int).Add(honest, big.NewInt(1))
	if forged.Cmp(scaleM1) > 0 {
		forged.Sub(honest, big.NewInt(1))
	}
	lhs := new(big.Int).Sub(scale, k)
	lhs.Mul(lhs, amount).Add(lhs, scaleM1)
	owed := new(big.Int).Sub(lhs, forged)
	owed.Mul(owed, new(big.Int).ModInverse(scale, p)).Mod(owed, p)
	if owed.Cmp(scaleM1) <= 0 {
		t.Fatalf("degenerate: the owed of the remainder %s is a u64 (%s)", forged, owed)
	}
	restore := SubstituteRemainderHint(func(_, _ *big.Int) *big.Int { return new(big.Int).Set(forged) })
	defer restore()
	a := w.Assignment()
	a.Owed = owed
	pairRefused(t, solveAssignment(t, ccs, a), "the owed of the remainder r + 1")
}

// TestStory1820ADeficitAbove2To65IsRefused: k = p - 2^64 - 1 on a zero note makes the deficit 2^64 - k = 2^65 + 1, which fits 66 bits and
// not 65; a zero note owes 0 at any k. The lookup refuses that k and so does the 128-bit check on K; with both removed the 65-bit bound
// still refuses it. Only the pair 'the deficit bound weakened to 66 bits, with the range check on K and the k lookup removed' accepts it.
func TestStory1820ADeficitAbove2To65IsRefused(t *testing.T) {
	ccs, v := setup(t)
	c := byName(t, v, "k_is_p_minus_1_zero_note")
	if num(c.W.Amount).Sign() != 0 || num(c.W.Owed).Sign() != 0 {
		t.Fatal("k_is_p_minus_1_zero_note is no longer a zero note: this test needs one (it owes 0 at any k)")
	}
	p := ecc.BN254.ScalarField()
	k := new(big.Int).Sub(p, new(big.Int).Add(scale, big.NewInt(1)))
	deficit := new(big.Int).Sub(scale, k)
	deficit.Mod(deficit, p)
	if want := new(big.Int).Add(new(big.Int).Lsh(big.NewInt(1), 65), big.NewInt(1)); deficit.Cmp(want) != 0 {
		t.Fatalf("the deficit is %s, want 2^65 + 1", deficit)
	}
	a := c.W.Assignment()
	a.K = k
	pairRefused(t, solveAssignment(t, ccs, a), "k = p - 2^64 - 1 on a zero note")
}
