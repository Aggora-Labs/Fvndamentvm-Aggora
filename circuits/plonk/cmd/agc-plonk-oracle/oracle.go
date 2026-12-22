// The proof-level test oracle for the Rust verifier (Story 14.5). `[CANDIDATE]`: nothing here clears I-9.
//
// gnark's `Verify` is the reference. This program is a TEST ORACLE ONLY: nothing in node/, wallet/ or any crate imports it, and no Go runs in
// a consensus path. It makes the proofs, flips their bits, asks gnark for its verdict on every variant, and writes a text corpus the Rust
// crate (plonk-verifier/) reads. See main.go for the command.
package main

import (
	"bytes"
	"crypto/sha256"
	"encoding/binary"
	"encoding/hex"
	"fmt"
	"math/big"
	"runtime"
	"sync"

	"github.com/consensys/gnark-crypto/ecc"
	"github.com/consensys/gnark-crypto/ecc/bn254/fr"
	bnplonk "github.com/consensys/gnark/backend/plonk/bn254"

	"agc.local/plonk/payment"
)

// Layout of the 512 B form inside gnark's 520 B serialisation (marshal.go Proof.writeTo): 8 points (256 B), a u32 count of claimed values (6),
// 6 scalars (192 B), the shifted opening's point (32 B) and claimed value (32 B), a u32 count of Bsb22 commitments (0).
const (
	ProofLen   = 512
	NativeLen  = 520
	NumPublic  = payment.PublicInputs
	pointsEnd  = 256
	scalarsEnd = 448
)

// Frame turns the 512 B form into gnark's native 520 B serialisation.
func Frame(p []byte) []byte {
	if len(p) != ProofLen {
		return nil
	}
	var b bytes.Buffer
	b.Write(p[:pointsEnd])
	_ = binary.Write(&b, binary.BigEndian, uint32(6))
	b.Write(p[pointsEnd:scalarsEnd])
	b.Write(p[scalarsEnd:ProofLen])
	_ = binary.Write(&b, binary.BigEndian, uint32(0))
	return b.Bytes()
}

// Unframe is the inverse of Frame; it returns an error unless the two counts are exactly 6 and 0.
func Unframe(n []byte) ([]byte, error) {
	if len(n) != NativeLen {
		return nil, fmt.Errorf("a native proof is %d B, got %d", NativeLen, len(n))
	}
	if binary.BigEndian.Uint32(n[pointsEnd:pointsEnd+4]) != 6 || binary.BigEndian.Uint32(n[NativeLen-4:]) != 0 {
		return nil, fmt.Errorf("the slice counts are not (6, 0)")
	}
	var b bytes.Buffer
	b.Write(n[:pointsEnd])
	b.Write(n[pointsEnd+4 : NativeLen-4])
	return b.Bytes(), nil
}

// Oracle holds one verifying key and answers gnark's verdict.
type Oracle struct {
	VKBytes []byte
	vk      bnplonk.VerifyingKey
}

// NewOracle reads a key in gnark's serialisation.
func NewOracle(vkBytes []byte) (*Oracle, error) {
	o := &Oracle{VKBytes: vkBytes}
	if _, err := o.vk.ReadFrom(bytes.NewReader(vkBytes)); err != nil {
		return nil, err
	}
	return o, nil
}

func (o *Oracle) VKSum() string {
	s := sha256.Sum256(o.VKBytes)
	return hex.EncodeToString(s[:])
}

// PublicVector reads 32-byte big-endian public inputs the way gnark's own witness reader does: canonical or refused.
func PublicVector(in [][]byte) (fr.Vector, bool) {
	v := make(fr.Vector, len(in))
	for i, b := range in {
		if len(b) != 32 || v[i].SetBytesCanonical(b) != nil {
			return nil, false
		}
	}
	return v, true
}

// ReducedVector reads them the way `fr.Element.SetBytes` does: reduced modulo r (an alias of a canonical input is accepted).
func ReducedVector(in [][]byte) (fr.Vector, bool) {
	v := make(fr.Vector, len(in))
	for i, b := range in {
		if len(b) != 32 {
			return nil, false
		}
		v[i].SetBytes(b)
	}
	return v, true
}

// VerdictNative is gnark's verdict on a native 520 B proof and public inputs: it reads the proof with `Proof.ReadFrom`, requires the whole input
// to be consumed, and calls `Verify`.
func (o *Oracle) VerdictNative(native []byte, pub fr.Vector) bool {
	if pub == nil {
		return false
	}
	var p bnplonk.Proof
	r := bytes.NewReader(native)
	if _, err := p.ReadFrom(r); err != nil || r.Len() != 0 {
		return false
	}
	return bnplonk.Verify(&p, &o.vk, pub) == nil
}

// Verdict is gnark's verdict on the 512 B form (a proof of any other length is refused: the format is exactly 512 B) with canonical inputs.
func (o *Oracle) Verdict(proof512 []byte, in [][]byte) bool {
	n := Frame(proof512)
	if n == nil {
		return false
	}
	pub, ok := PublicVector(in)
	if !ok {
		return false
	}
	return o.VerdictNative(n, pub)
}

// FlipBit returns a copy of b with bit i flipped; bit 0 is the most significant bit of byte 0.
func FlipBit(b []byte, i int) []byte {
	c := append([]byte{}, b...)
	c[i/8] ^= 0x80 >> uint(i%8)
	return c
}

func parallel(n int, f func(i int)) {
	var wg sync.WaitGroup
	next := make(chan int, n)
	for i := 0; i < n; i++ {
		next <- i
	}
	close(next)
	for w := 0; w < runtime.NumCPU(); w++ {
		wg.Add(1)
		go func() {
			defer wg.Done()
			for i := range next {
				f(i)
			}
		}()
	}
	wg.Wait()
}

// ProofFlips is gnark's verdict ('1' accept, '0' refuse) for each of the 4,096 single-bit flips of the proof.
func (o *Oracle) ProofFlips(proof512 []byte, in [][]byte) string {
	out := make([]byte, ProofLen*8)
	parallel(len(out), func(i int) {
		out[i] = '0'
		if o.Verdict(FlipBit(proof512, i), in) {
			out[i] = '1'
		}
	})
	return string(out)
}

// InputFlips is gnark's verdict for each of the 10 x 256 single-bit flips of the public inputs (input k, bit j is index k*256+j).
func (o *Oracle) InputFlips(proof512 []byte, in [][]byte) string {
	out := make([]byte, len(in)*256)
	parallel(len(out), func(i int) {
		c := make([][]byte, len(in))
		for k := range in {
			c[k] = append([]byte{}, in[k]...)
		}
		k, j := i/256, i%256
		c[k] = FlipBit(c[k], j)
		out[i] = '0'
		if o.Verdict(proof512, c) {
			out[i] = '1'
		}
	})
	return string(out)
}

// AddModulus returns b + m as 32 bytes if it fits in 256 bits, else nil. (Used for x + p and v + r aliases.)
func AddModulus(b []byte, m *big.Int) []byte {
	v := new(big.Int).SetBytes(b)
	v.Add(v, m)
	if v.BitLen() > 256 {
		return nil
	}
	out := make([]byte, 32)
	v.FillBytes(out)
	return out
}

var _ = ecc.BN254
