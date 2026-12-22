// Package payment is AGC's one-input PLONK payment circuit: one private spend of one note into the notes of output slots 0 and 1 (Story 14.4,
// Epic 14, D-233, D-234; REPLACED in Story 24.7a by the circuit of Story 17.26a: D-837, D-900, D-901, D-904, D-907, D-909). ../REGISTRY.md is
// the registry and section 9 states the statement.
//
// `[CANDIDATE]`: nothing here is audited and nothing clears I-9.
//
// The two circuits of this module share this package's per-input rules (SpendChecks, called once here and twice by ../payment2), the sponge
// and its roles, the tree walk, the demurrage check and the k lookup (klookup.go): one copy of each (Story 24.7a folded the copies of Story
// 17.26a together, DW-1894).
//
// Every number in this file is part of the verification key: changing one is a new circuit (H-4).
package payment

import "math/big"

const (
	// TreeDepth is the depth of the note tree (D-227): 2^40 leaves.
	TreeDepth = 40
	// CityBits: a city id is below 2^16 = 65,536; a 16-bit decomposition is exactly that bound.
	CityBits = 16

	CtLen  = 40 // an output's ciphertext: value 8 + rseed 32
	TagLen = 4  // an output's view tag: 4 bytes for BOTH outputs (D-904 item 4, D-907 item 1)
	// BlobLen is what each output's digest binds of the bytes carried: ciphertext || tag, 44 B. No ephemeral key (D-848 item 2).
	BlobLen = CtLen + TagLen
	// WordBytes: the blob is packed into 31-byte big-endian words from the front.
	WordBytes = 31
	BlobWords = (BlobLen + WordBytes - 1) / WordBytes

	// PublicInputs is the number of public inputs, in the order of Circuit's public fields.
	PublicInputs = 10

	// Powers is the number of G1 powers of tau the circuit needs: the domain (2^16) plus 3 (gnark's PLONK opens a degree n+2 polynomial). The
	// keys' builder refuses a circuit that needs any other number, so growing the circuit is a decision, not a quiet change.
	Powers = 65539
)

// The domain tags this package hashes under (H-1), the big-endian integer of an ASCII string, the FIRST element every hash absorbs. The k tree's
// two are in klookup_hash.go. The trailer hash's tag is not here: the circuit takes that hash as a private value it does not open (the node
// derives it).
var (
	tagPK         = hexInt("4147432f76312f706b")                 // "AGC/v1/pk"
	tagNote       = hexInt("4147432f76312f6e6f7465")             // "AGC/v1/note"
	tagNode       = hexInt("4147432f76312f6e6f6465")             // "AGC/v1/node"
	tagNullifier  = hexInt("4147432f76312f6e756c6c6966696572")   // "AGC/v1/nullifier"
	tagCiphertext = hexInt("4147432f76312f63697068657274657874") // "AGC/v1/ciphertext"

	scale   = new(big.Int).Lsh(big.NewInt(1), 64) // the demurrage fixed-point scale 2^64
	scaleM1 = new(big.Int).Sub(scale, big.NewInt(1))
	two64   = scale // the sponge's capacity multiplier
)

func hexInt(s string) *big.Int {
	v, ok := new(big.Int).SetString(s, 16)
	if !ok {
		panic("bad hex literal " + s)
	}
	return v
}
