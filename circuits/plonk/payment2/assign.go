package payment2

import (
	"encoding/hex"
	"encoding/json"
	"fmt"
	"math/big"
	"os"
)

// Witness is one complete assignment in the form the Rust vector bin writes it (testdata/cases2.json): decimal or 0x-prefixed strings for
// numbers, hex for byte strings. It is parsed here and nowhere computed.
type Witness struct {
	Root        string   `json:"root"`
	NfA         string   `json:"nf_a"`
	NfB         string   `json:"nf_b"`
	Out0        string   `json:"out0"`
	Out1        string   `json:"out1"`
	Epoch       string   `json:"epoch"`
	CityA       string   `json:"city_a"`
	OwedA       string   `json:"owed_a"`
	CityB       string   `json:"city_b"`
	OwedB       string   `json:"owed_b"`
	Fee         string   `json:"fee"`
	Ct0         string   `json:"ct0"`
	Ct1         string   `json:"ct1"`
	Sk          string   `json:"sk"`
	AmountA     string   `json:"amount_a"`
	RInA        string   `json:"r_in_a"`
	StampA      string   `json:"stamp_a"`
	IndexA      string   `json:"index_a"`
	PathA       []string `json:"path_a"`
	AgeA        string   `json:"age_a"`
	KA          string   `json:"k_a"`
	KPathA      []string `json:"k_path_a"`
	AmountB     string   `json:"amount_b"`
	RInB        string   `json:"r_in_b"`
	StampB      string   `json:"stamp_b"`
	IndexB      string   `json:"index_b"`
	PathB       []string `json:"path_b"`
	AgeB        string   `json:"age_b"`
	KB          string   `json:"k_b"`
	KPathB      []string `json:"k_path_b"`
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
		Root: num(w.Root), NfA: num(w.NfA), NfB: num(w.NfB), Out0: num(w.Out0), Out1: num(w.Out1), Epoch: num(w.Epoch),
		CityA: num(w.CityA), OwedA: num(w.OwedA), CityB: num(w.CityB), OwedB: num(w.OwedB), Fee: num(w.Fee), Ct0: num(w.Ct0), Ct1: num(w.Ct1),
		Sk:      num(w.Sk),
		AmountA: num(w.AmountA), RInA: num(w.RInA), StampA: num(w.StampA), IndexA: num(w.IndexA), AgeA: num(w.AgeA), KA: num(w.KA),
		AmountB: num(w.AmountB), RInB: num(w.RInB), StampB: num(w.StampB), IndexB: num(w.IndexB), AgeB: num(w.AgeB), KB: num(w.KB),
		Pk0: num(w.Pk0), V0: num(w.V0), R0: num(w.R0), Pk1: num(w.Pk1), V1: num(w.V1), R1: num(w.R1), TrailerHash: num(w.TrailerHash),
	}
	if len(w.PathA) != TreeDepth || len(w.PathB) != TreeDepth || len(w.KPathA) != KTreeDepth || len(w.KPathB) != KTreeDepth {
		panic("a path of the wrong length in a vector file")
	}
	for i := 0; i < TreeDepth; i++ {
		c.PathA[i], c.PathB[i] = num(w.PathA[i]), num(w.PathB[i])
	}
	for i := 0; i < KTreeDepth; i++ {
		c.KPathA[i], c.KPathB[i] = num(w.KPathA[i]), num(w.KPathB[i])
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
		Root: a.Root, NfA: a.NfA, NfB: a.NfB, Out0: a.Out0, Out1: a.Out1, Epoch: a.Epoch, CityA: a.CityA, OwedA: a.OwedA,
		CityB: a.CityB, OwedB: a.OwedB, Fee: a.Fee, Ct0: a.Ct0, Ct1: a.Ct1,
	}
}

// Case is one named entry of testdata/cases2.json (see ../payment's Case for Forge).
type Case struct {
	Name   string      `json:"name"`
	Expect string      `json:"expect"` // "accept" or "refuse"
	Why    string      `json:"why"`
	Forge  [][2]string `json:"forge"`
	W      Witness     `json:"w"`
}

// Vectors is testdata/cases2.json.
type Vectors struct {
	Layout struct {
		PublicInputs []string `json:"public_inputs"`
	} `json:"layout"`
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
