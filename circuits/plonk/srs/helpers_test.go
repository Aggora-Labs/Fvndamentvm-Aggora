package srs

import (
	"math/big"
	"testing"

	"github.com/consensys/gnark-crypto/ecc/bn254"
)

var modulusP, _ = new(big.Int).SetString("30644e72e131a029b85045b68181585d97816a916871ca8d3c208c16d87cfd47", 16)

// addModulus replaces the 32-byte big-endian x with x + p (the same residue, not canonical).
func addModulus(x []byte) {
	v := new(big.Int).SetBytes(x)
	v.Add(v, modulusP)
	b := v.Bytes()
	if len(b) > 32 {
		panic("x + p does not fit in 32 bytes")
	}
	for i := range x {
		x[i] = 0
	}
	copy(x[32-len(b):], b)
}

// g2generator is the standard G2 generator in the file layout x.c0 || x.c1 || y.c0 || y.c1.
func g2generator() []byte {
	_, _, _, g2 := bn254.Generators()
	out := make([]byte, 0, 128)
	for _, e := range [4]interface{ Bytes() [32]byte }{&g2.X.A0, &g2.X.A1, &g2.Y.A0, &g2.Y.A1} {
		b := e.Bytes()
		out = append(out, b[:]...)
	}
	return out
}

// twistPointOutsideG2 returns a G2 file (layout x.c0 || x.c1 || y.c0 || y.c1) holding a point of y^2 = x^3 + 3/(9+u) that is not in G2.
func twistPointOutsideG2(t *testing.T) []byte {
	t.Helper()
	var b2 bn254.G2Affine // only to reach the E2 type
	bt := b2.X
	bt.A0.SetUint64(9)
	bt.A1.SetUint64(1)
	bt.Inverse(&bt)
	var three = b2.X
	three.A0.SetUint64(3)
	bt.Mul(&bt, &three) // 3 / (9 + u)
	for i := uint64(1); i < 1000; i++ {
		var q bn254.G2Affine
		q.X.A0.SetUint64(i)
		q.X.A1.SetUint64(1)
		rhs := q.X
		rhs.Square(&rhs)
		rhs.Mul(&rhs, &q.X)
		rhs.Add(&rhs, &bt)
		var y = rhs
		if y.Legendre() != 1 {
			continue
		}
		y.Sqrt(&rhs)
		q.Y = y
		if q.IsOnCurve() && !q.IsInSubGroup() {
			out := make([]byte, 0, 128)
			for _, e := range [4]interface{ Bytes() [32]byte }{&q.X.A0, &q.X.A1, &q.Y.A0, &q.Y.A1} {
				bb := e.Bytes()
				out = append(out, bb[:]...)
			}
			return out
		}
	}
	t.Fatal("no twist point outside G2 found")
	return nil
}
