// Package payment2 is AGC's TWO-INPUT PLONK payment circuit (Story 14.7; REPLACED in Story 24.7a by the circuit of Story 17.26a): two notes of one
// spending key, each paying its own demurrage to its own city, into the notes of output slots 0 and 1 and one fee. ../REGISTRY.md section 9
// states the statement.
//
// `[CANDIDATE]`: nothing here is audited and nothing clears I-9.
//
// The per-input rules are ../payment's SpendChecks, called twice; the hashes and tags are that package's.
//
// Every number in this file is part of the verification key: changing one is a new circuit (H-4).
package payment2

import "agc.local/plonk/payment"

const (
	// PublicInputs is the number of public inputs, in the order of Circuit's public fields.
	PublicInputs = 13

	// Powers is the number of G1 powers of tau the circuit needs: the domain (2^17) plus 3. The keys' builder refuses a circuit that needs any
	// other number, so growing the circuit is a decision, not a quiet change.
	Powers = 131075

	TreeDepth  = payment.TreeDepth
	KTreeDepth = payment.KTreeDepth
	CtLen      = payment.CtLen
	TagLen     = payment.TagLen
	CityBits   = payment.CityBits
)
