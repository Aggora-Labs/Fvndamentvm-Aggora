package payment

import (
	"encoding/hex"
	"encoding/json"
	"fmt"
	"math/big"
	"os"
)

// Witness is one complete assignment in the form the Rust vector bin writes it (testdata/cases.json): decimal or 0x-prefixed strings for
// numbers, hex for byte strings. It is parsed here and nowhere computed: every value, derived or not, comes from Rust.
type Witness struct {
	Root        string   `json:"root"`
	Nullifier   string   `json:"nullifier"`
	Out0        string   `json:"out0"`
	Out1        string   `json:"out1"`
	Epoch       string   `json:"epoch"`
	City        string   `json:"city"`
	Fee         string   `json:"fee"`
	Owed        string   `json:"owed"`
	Ct0         string   `json:"ct0"`
	Ct1         string   `json:"ct1"`
	Sk          string   `json:"sk"`
	Amount      string   `json:"amount"`
	RIn         string   `json:"r_in"`
	Stamp       string   `json:"stamp"`
	Index       string   `json:"index"`
	Path        []string `json:"path"`
	Age         string   `json:"age"`
	K           string   `json:"k"`
	KPath       []string `json:"k_path"`
	Pk0         string   `json:"pk0"`
	V0          string   `json:"v0"`
	R0          string   `json:"r0"`
	Pk1         string   `json:"pk1"`
	V1          string   `json:"v1"`
	R1          string   `json:"r1"`
	Cipher0     string   `json:"cipher0"`
	Tag0        string   `json:"tag0"`
	Cipher1     string   `json:"cipher1"`
	Tag1        string   `json:"tag1"`
	TrailerHash string   `json:"trailer_hash"`
}

func num(s string) *big.Int {
	v, ok := new(big.Int).SetString(s, 0)
	if !ok {
		panic("bad number in a vector file")
	}
	return v
}

func bytesOf(s string, n int) []byte {
	b, err := hex.DecodeString(s)
	if err != nil || len(b) != n {
		panic(fmt.Sprintf("bad byte string in a vector file (want %d bytes)", n))
	}
	return b
}

// Assignment turns a Witness into a circuit assignment. Values are NOT reduced here: gnark reduces a big.Int modulo the field.
func (w *Witness) Assignment() *Circuit {
	c := &Circuit{
		Root: num(w.Root), Nullifier: num(w.Nullifier), Out0: num(w.Out0), Out1: num(w.Out1), Epoch: num(w.Epoch), City: num(w.City),
		Fee: num(w.Fee), Owed: num(w.Owed), Ct0: num(w.Ct0), Ct1: num(w.Ct1),
		Sk: num(w.Sk), Amount: num(w.Amount), RIn: num(w.RIn), Stamp: num(w.Stamp), Index: num(w.Index), Age: num(w.Age), K: num(w.K),
		Pk0: num(w.Pk0), V0: num(w.V0), R0: num(w.R0), Pk1: num(w.Pk1), V1: num(w.V1), R1: num(w.R1), TrailerHash: num(w.TrailerHash),
	}
	if len(w.Path) != TreeDepth || len(w.KPath) != KTreeDepth {
		panic("a path of the wrong length in a vector file")
	}
	for i, p := range w.Path {
		c.Path[i] = num(p)
	}
	for i, p := range w.KPath {
		c.KPath[i] = num(p)
	}
	c0, c1 := bytesOf(w.Cipher0, CtLen), bytesOf(w.Cipher1, CtLen)
	for i := 0; i < CtLen; i++ {
		c.Cipher0[i], c.Cipher1[i] = int(c0[i]), int(c1[i])
	}
	t0, t1 := bytesOf(w.Tag0, TagLen), bytesOf(w.Tag1, TagLen)
	for i := 0; i < TagLen; i++ {
		c.Tag0[i], c.Tag1[i] = int(t0[i]), int(t1[i])
	}
	return c
}

// PublicOnly is the public part of an assignment, for a verifier.
func (w *Witness) PublicOnly() *Circuit {
	a := w.Assignment()
	return &Circuit{
		Root: a.Root, Nullifier: a.Nullifier, Out0: a.Out0, Out1: a.Out1, Epoch: a.Epoch, City: a.City, Fee: a.Fee, Owed: a.Owed,
		Ct0: a.Ct0, Ct1: a.Ct1,
	}
}

// Case is one named entry of testdata/cases.json. Forge, on an attack case, is what a freed wire would have to hold for the witness to
// solve: pairs (the value an honest circuit has on the wire, the value a dishonest prover would put there). The circuit has no such wire, so
// it refuses; the tests use the pairs to play that prover against a mutant that has one.
type Case struct {
	Name   string      `json:"name"`
	Expect string      `json:"expect"` // "accept" or "refuse"
	Why    string      `json:"why"`
	Forge  [][2]string `json:"forge"`
	W      Witness     `json:"w"`
}

// Vectors is testdata/cases.json.
type Vectors struct {
	Layout struct {
		Depth        int      `json:"depth"`
		KDepth       int      `json:"k_depth"`
		Ct           int      `json:"ct"`
		Tag          int      `json:"tag"`
		Blob         int      `json:"blob"`
		PublicInputs []string `json:"public_inputs"`
	} `json:"layout"`
	HashVectors []struct {
		Role string   `json:"role"`
		In   []string `json:"in"`
		Out  string   `json:"out"`
	} `json:"hash_vectors"`
	// DigestVectors: slot 0 carries the trailer hash H, slot 1 has H empty.
	DigestVectors []struct {
		Slot int    `json:"slot"`
		Ct   string `json:"ct"`
		Tag  string `json:"tag"`
		H    string `json:"h"`
		Out  string `json:"out"`
	} `json:"digest_vectors"`
	Tree struct {
		EmptyChain []string `json:"empty_chain"`
		Convention struct {
			Leaf  string   `json:"leaf"`
			Index string   `json:"index"`
			Path  []string `json:"path"`
			Root  string   `json:"root"`
		} `json:"convention"`
	} `json:"tree"`
	Cases []Case `json:"cases"`
}

// LoadVectors reads the vector file the Rust bin wrote.
func LoadVectors(path string) (*Vectors, error) {
	b, err := os.ReadFile(path)
	if err != nil {
		return nil, err
	}
	var v Vectors
	if err := json.Unmarshal(b, &v); err != nil {
		return nil, err
	}
	return &v, nil
}

// PlusOne is s + 1, as a decimal string (the public-input flips of the key tests).
func PlusOne(s string) string { return new(big.Int).Add(num(s), big.NewInt(1)).String() }
