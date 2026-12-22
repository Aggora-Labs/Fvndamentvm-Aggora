package payment

import "github.com/consensys/gnark/frontend"

// Circuit is the statement and witness of one payment: one private spend of one note into the notes of output slots 0 and 1. The slots have
// no roles: neither is bound to the spender's key, and nothing says which one is the change (D-837 item 2, D-907 item 2).
//
// It proves, for the note being spent: SpendChecks (ownership, membership, the nullifier over the note's own blinding, the private age, the
// table's k for it, the minimum owed); and for the whole: value is conserved, amount = v0 + v1 + owed + fee, every term a u64; each output
// commitment is H(pk_i, v_i, r_i, epoch) with a FREE pk_i; slot 0's digest binds ciphertext || tag || trailer hash and slot 1's binds
// ciphertext || tag; the city is below 65,536.
//
// What it does NOT check, and the node must: that `root` is in the recent-root window, that `epoch` is the block's, that `fee` meets the
// per-byte floor, that the nullifier is unspent, that each digest is the digest of the bytes carried, and that the trailer hash slot 0's
// digest absorbs is the one of the carried `flag || trailer`; also that the city is a roster city a payment may name (the circuit bounds it
// below 65,536 only) and that every public field element is carried canonically, below p. It does NOT check the age or k: no one outside
// sees them.
//
// THE PUBLIC INPUTS, in the order of the proof's binding (TestStory1726aPublicInputsOrder pins it):
//
//	1 Root  2 Nullifier  3 Out0  4 Out1  5 Epoch  6 City  7 Fee  8 Owed  9 Ct0  10 Ct1
type Circuit struct {
	Root      frontend.Variable `gnark:",public"`
	Nullifier frontend.Variable `gnark:",public"`
	Out0      frontend.Variable `gnark:",public"`
	Out1      frontend.Variable `gnark:",public"`
	Epoch     frontend.Variable `gnark:",public"`
	City      frontend.Variable `gnark:",public"`
	Fee       frontend.Variable `gnark:",public"`
	Owed      frontend.Variable `gnark:",public"`
	Ct0       frontend.Variable `gnark:",public"`
	Ct1       frontend.Variable `gnark:",public"`

	// The spent note.
	Sk     frontend.Variable
	Amount frontend.Variable
	RIn    frontend.Variable
	Stamp  frontend.Variable
	Index  frontend.Variable
	Path   [TreeDepth]frontend.Variable
	// Its age, the table's k for that age, and the path of that leaf in the k tree.
	Age   frontend.Variable
	K     frontend.Variable
	KPath [KTreeDepth]frontend.Variable
	// The two output notes, by slot.
	Pk0, V0, R0 frontend.Variable
	Pk1, V1, R1 frontend.Variable
	// What each output carries (D-17: a hash is bound, the encryption is not proved), by slot.
	Cipher0 [CtLen]frontend.Variable
	Tag0    [TagLen]frontend.Variable
	Cipher1 [CtLen]frontend.Variable
	Tag1    [TagLen]frontend.Variable
	// The trailer hash, which slot 0's digest absorbs and the circuit does not open.
	TrailerHash frontend.Variable
}

// Define is the constraint system.
func (c *Circuit) Define(a frontend.API) error {
	// Typed integers. Each decomposition is the range check. The age has none here: KLookup bounds it to 13 bits.
	bits(a, c.Epoch, 32)      // why:range
	bits(a, c.K, 128)         // why:range
	bits(a, c.City, CityBits) // why:city
	bits(a, c.Fee, 64)        // why:range
	bits(a, c.Owed, 64)       // why:range
	bits(a, c.Amount, 64)     // why:range
	bits(a, c.V0, 64)         // why:range
	bits(a, c.V1, 64)         // why:range
	bits(a, c.Stamp, 32)      // why:range
	for i := 0; i < CtLen; i++ {
		bits(a, c.Cipher0[i], 8) // why:range
		bits(a, c.Cipher1[i], 8) // why:range
	}
	for i := 0; i < TagLen; i++ {
		bits(a, c.Tag0[i], 8) // why:range
		bits(a, c.Tag1[i], 8) // why:range
	}

	pk := HashPK(a, c.Sk)
	SpendChecks(a, &SpendInput{
		Pk: pk, Sk: c.Sk, Amount: c.Amount, RIn: c.RIn, Stamp: c.Stamp, Index: c.Index, Path: c.Path[:],
		Age: c.Age, K: c.K, KPath: &c.KPath,
		Root: c.Root, Nullifier: c.Nullifier, Epoch: c.Epoch, Owed: c.Owed,
	})

	// Conservation. Every term is below 2^64, so the sum is below 2^66 and nothing wraps.
	a.AssertIsEqual(c.Amount, a.Add(c.V0, c.V1, c.Owed, c.Fee)) // why:conservation

	// The outputs, stamped with the spend's epoch, each to whatever key its slot names.
	a.AssertIsEqual(HashNote(a, c.Pk0, c.V0, c.R0, c.Epoch), c.Out0) // why:out0
	a.AssertIsEqual(HashNote(a, c.Pk1, c.V1, c.R1, c.Epoch), c.Out1) // why:out1

	// Each output's bytes; slot 0 also the trailer hash.
	a.AssertIsEqual(HashCiphertext0(a, c.Cipher0[:], c.Tag0[:], c.TrailerHash), c.Ct0) // why:digest0
	a.AssertIsEqual(HashCiphertext1(a, c.Cipher1[:], c.Tag1[:]), c.Ct1)                // why:digest1
	return nil
}
