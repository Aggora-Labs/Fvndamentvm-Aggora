package payment

import (
	"fmt"

	"github.com/consensys/gnark-crypto/ecc"
	"github.com/consensys/gnark/constraint"
	"github.com/consensys/gnark/frontend"
	"github.com/consensys/gnark/frontend/cs/scs"
)

// Compile builds the constraint system (PLONK's sparse form, BN254) and REFUSES one that carries a commitment (NoCommitments).
func Compile() (constraint.ConstraintSystem, error) {
	ccs, err := frontend.Compile(ecc.BN254.ScalarField(), scs.NewBuilder, &Circuit{})
	if err != nil {
		return nil, err
	}
	if err := NoCommitments(ccs); err != nil {
		return nil, err
	}
	return ccs, nil
}

// NoCommitments fails when the compiled constraint system has any commitment: std/rangecheck, std/commitments and anything that adds a
// commit-and-prove step are forbidden (CVE-2024-45040 class, the epic's rule). It is the only way this module compiles.
func NoCommitments(ccs constraint.ConstraintSystem) error {
	if n := len(ccs.GetCommitments().CommitmentIndexes()); n != 0 {
		return fmt.Errorf("the compiled circuit has %d commitment(s): a commit-and-prove step (std/rangecheck, std/commitments, logderivative lookups) is forbidden here", n)
	}
	return nil
}
