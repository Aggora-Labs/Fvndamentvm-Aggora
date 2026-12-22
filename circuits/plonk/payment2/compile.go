package payment2

import (
	"agc.local/plonk/payment"
	"github.com/consensys/gnark-crypto/ecc"
	"github.com/consensys/gnark/constraint"
	"github.com/consensys/gnark/frontend"
	"github.com/consensys/gnark/frontend/cs/scs"
)

// Compile builds the constraint system (PLONK's sparse form, BN254) and REFUSES one that carries a commitment (payment.NoCommitments).
func Compile() (constraint.ConstraintSystem, error) {
	ccs, err := frontend.Compile(ecc.BN254.ScalarField(), scs.NewBuilder, &Circuit{})
	if err != nil {
		return nil, err
	}
	if err := payment.NoCommitments(ccs); err != nil {
		return nil, err
	}
	return ccs, nil
}
