package payment

// Poseidon2 over BN254 (the width-4 instance of barretenberg, the hash of poseidon2/ the Rust crate) and AGC's tagged sponge, as CONSTRAINTS.
// There is no native (off-circuit) copy of either anywhere in this module: every hash value a test needs comes from the Rust vector bin
// (../vectors), and static_test.go's TestConstantsAreRusts proves these constants equal poseidon2/src/constants.rs.
// The nullifier takes the note's blinding (D-900 item 2), and the ciphertext digest has no ephemeral key, a 4-byte tag, and in slot 0 the
// trailer hash (D-848 item 2, D-901 item 1, D-904, D-907 item 4).
import (
	"math/big"

	"github.com/consensys/gnark/frontend"
)

var (
	rcB   [64][4]*big.Int
	diagB [4]*big.Int
)

func init() {
	for r := range roundConstantsHex {
		for i, h := range roundConstantsHex[r] {
			rcB[r][i] = hexInt(h)
		}
	}
	for i, h := range internalDiagHex {
		diagB[i] = hexInt(h)
	}
}

// m4 is the paper's M_E for width 4 (poseidon2/src/lib.rs DEFAULT_MDS), in its fast form.
func m4(a frontend.API, s *[4]frontend.Variable) {
	t0 := a.Add(s[0], s[1])
	t1 := a.Add(s[2], s[3])
	t2 := a.Add(a.Mul(s[1], 2), t1)
	t3 := a.Add(a.Mul(s[3], 2), t0)
	t4 := a.Add(a.Mul(t1, 4), t3)
	t5 := a.Add(a.Mul(t0, 4), t2)
	t6 := a.Add(t3, t5)
	t7 := a.Add(t2, t4)
	s[0], s[1], s[2], s[3] = t6, t5, t7, t4
}

// sbox is x^5.
func sbox(a frontend.API, x frontend.Variable) frontend.Variable {
	x2 := a.Mul(x, x)
	x4 := a.Mul(x2, x2)
	return a.Mul(x4, x)
}

func permute(a frontend.API, s *[4]frontend.Variable) {
	m4(a, s)
	for r := 0; r < 64; r++ {
		if r < 4 || r >= 60 {
			for i := 0; i < 4; i++ {
				s[i] = sbox(a, a.Add(s[i], rcB[r][i]))
			}
			m4(a, s)
		} else {
			s[0] = sbox(a, a.Add(s[0], rcB[r][0]))
			sum := a.Add(s[0], s[1], s[2], s[3])
			for i := 0; i < 4; i++ {
				s[i] = a.Add(a.Mul(s[i], diagB[i]), sum)
			}
		}
	}
}

// sponge: rate 3, capacity 1 starting at N * 2^64, inputs added into the rate lanes three at a time with a permutation after each
// block, the last block zero-padded, output lane 0 (REGISTRY.md section 1).
func sponge(a frontend.API, in ...frontend.Variable) frontend.Variable {
	s := [4]frontend.Variable{0, 0, 0, new(big.Int).Mul(big.NewInt(int64(len(in))), two64)}
	for b := 0; b < (len(in)+2)/3; b++ {
		for l := 0; l < 3; l++ {
			if i := 3*b + l; i < len(in) {
				s[l] = a.Add(s[l], in[i])
			}
		}
		permute(a, &s)
	}
	return s[0]
}

// The roles. Each puts its own domain tag first (H-1); no code outside this file hashes (klookup_hash.go holds the k tree's two).

func hashPK(a frontend.API, sk frontend.Variable) frontend.Variable {
	return sponge(a, tagPK, sk)
}

func hashNote(a frontend.API, pk, amount, r, stamp frontend.Variable) frontend.Variable {
	return sponge(a, tagNote, pk, amount, r, stamp)
}

func hashNode(a frontend.API, left, right frontend.Variable) frontend.Variable {
	return sponge(a, tagNode, left, right)
}

// hashNullifier is H(TAG_NULLIFIER, sk, commitment, r) (D-900 item 2). `r` MUST be the very wire that opens the commitment: a free r is
// unlimited double spending, since every r gives another nullifier for one note.
func hashNullifier(a frontend.API, sk, commitment, r frontend.Variable) frontend.Variable {
	return sponge(a, tagNullifier, sk, commitment, r)
}

// blobWords packs ciphertext || tag into 31-byte big-endian words from the front, the last one shorter. The bytes must already be
// range-checked to 8 bits.
func blobWords(a frontend.API, ct, tag []frontend.Variable) []frontend.Variable {
	blob := make([]frontend.Variable, 0, BlobLen)
	blob = append(blob, ct...)
	blob = append(blob, tag...)
	words := make([]frontend.Variable, BlobWords)
	for i := range words {
		words[i] = 0
	}
	for i, b := range blob {
		words[i/WordBytes] = a.Add(a.Mul(words[i/WordBytes], 256), b)
	}
	return words
}

// HashCiphertext0 is the digest of output slot 0: H(TAG_CIPHERTEXT, 44, w0, w1, h). `h` is the trailer hash, H(flag || trailer) as the node
// derives it under its own tag (REGISTRY.md section 9): the circuit does not open it, it only binds it. Slot 0 absorbs it whichever role slot
// 0 holds (D-904 item 5).
func HashCiphertext0(a frontend.API, ct, tag []frontend.Variable, trailerHash frontend.Variable) frontend.Variable {
	in := []frontend.Variable{tagCiphertext, BlobLen}
	in = append(in, blobWords(a, ct, tag)...)
	in = append(in, trailerHash)
	return sponge(a, in...)
}

// HashCiphertext1 is the digest of output slot 1: H(TAG_CIPHERTEXT, 44, w0, w1). The sponge's capacity holds the number of inputs, so a
// slot-1 digest is never a slot-0 digest.
func HashCiphertext1(a frontend.API, ct, tag []frontend.Variable) frontend.Variable {
	in := []frontend.Variable{tagCiphertext, BlobLen}
	in = append(in, blobWords(a, ct, tag)...)
	return sponge(a, in...)
}
