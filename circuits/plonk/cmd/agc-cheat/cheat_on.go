//go:build agc_cheat

package main

// The CHEATING build: compiled only by circuits/plonk/results/cheating-prover.sh, with -tags agc_cheat, in a scratch copy of the module whose vendored
// gnark carries circuits/plonk/results/cheating-prover.patch. The two names below exist only in the patched gnark, so this file does NOT compile against
// the real vendored tree: a cheating build of the repository itself cannot be made by mistake.

import (
	plonkbn254 "github.com/consensys/gnark/backend/plonk/bn254"
	csbn254 "github.com/consensys/gnark/constraint/bn254"
)

const cheatBuild = true

// cheatReset clears the patched solver's record before a proof.
func cheatReset() { csbn254.AGCCheatReset() }

// cheatRecord is what the last proof's patched solver found unsatisfied and how many quotient coefficients the patched prover dropped.
func cheatRecord() (unsatisfied []int, dropped int64) {
	return csbn254.AGCCheatRecorded(), plonkbn254.AGCCheatDropped()
}
