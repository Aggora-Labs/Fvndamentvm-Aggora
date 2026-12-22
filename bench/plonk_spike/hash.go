package main

// Poseidon2 (bb's t=4 form) natively and in the circuit, and AGC's tagged sponge (circuits/payment/src/hash.nr), both written once each.
import (
	"math/big"

	"github.com/consensys/gnark-crypto/ecc/bn254/fr"
	"github.com/consensys/gnark/frontend"
)

var diag [4]fr.Element
var rc [64][4]fr.Element
var diagB [4]*big.Int
var rcB [64][4]*big.Int

func init() {
	for i, h := range diagHex {
		diag[i].SetString(h)
		diagB[i], _ = new(big.Int).SetString(h[2:], 16)
	}
	for r := range rcHex {
		for i, h := range rcHex[r] {
			rc[r][i].SetString(h)
			rcB[r][i], _ = new(big.Int).SetString(h[2:], 16)
		}
	}
}

func m4(s *[4]fr.Element) {
	var t0, t1, t2, t3, t4, t5, t6, t7 fr.Element
	t0.Add(&s[0], &s[1])
	t1.Add(&s[2], &s[3])
	t2.Add(&s[1], &s[1]).Add(&t2, &t1)
	t3.Add(&s[3], &s[3]).Add(&t3, &t0)
	t4.Add(&t1, &t1).Add(&t4, &t4).Add(&t4, &t3)
	t5.Add(&t0, &t0).Add(&t5, &t5).Add(&t5, &t2)
	t6.Add(&t3, &t5)
	t7.Add(&t2, &t4)
	s[0], s[1], s[2], s[3] = t6, t5, t7, t4
}

func sb(x *fr.Element) {
	var y fr.Element
	y.Square(x).Square(&y).Mul(&y, x)
	*x = y
}

func perm(s *[4]fr.Element) {
	m4(s)
	for r := 0; r < 64; r++ {
		if r < 4 || r >= 60 {
			for i := 0; i < 4; i++ {
				s[i].Add(&s[i], &rc[r][i])
				sb(&s[i])
			}
			m4(s)
		} else {
			s[0].Add(&s[0], &rc[r][0])
			sb(&s[0])
			var sum fr.Element
			for i := 0; i < 4; i++ {
				sum.Add(&sum, &s[i])
			}
			for i := 0; i < 4; i++ {
				s[i].Mul(&s[i], &diag[i]).Add(&s[i], &sum)
			}
		}
	}
}

var two64 = new(big.Int).Lsh(big.NewInt(1), 64)

func sponge(in []fr.Element) fr.Element {
	var s [4]fr.Element
	var n fr.Element
	n.SetBigInt(new(big.Int).Mul(big.NewInt(int64(len(in))), two64))
	s[3] = n
	for b := 0; b < (len(in)+2)/3; b++ {
		for l := 0; l < 3; l++ {
			if i := 3*b + l; i < len(in) {
				s[l].Add(&s[l], &in[i])
			}
		}
		perm(&s)
	}
	return s[0]
}

// ---- in the circuit ----

func cm4(a frontend.API, s *[4]frontend.Variable) {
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

func csb(a frontend.API, x frontend.Variable) frontend.Variable {
	x2 := a.Mul(x, x)
	x4 := a.Mul(x2, x2)
	return a.Mul(x4, x)
}

func cperm(a frontend.API, s *[4]frontend.Variable) {
	cm4(a, s)
	for r := 0; r < 64; r++ {
		if r < 4 || r >= 60 {
			for i := 0; i < 4; i++ {
				s[i] = csb(a, a.Add(s[i], rcB[r][i]))
			}
			cm4(a, s)
		} else {
			s[0] = csb(a, a.Add(s[0], rcB[r][0]))
			sum := a.Add(s[0], s[1], s[2], s[3])
			for i := 0; i < 4; i++ {
				s[i] = a.Add(a.Mul(s[i], diagB[i]), sum)
			}
		}
	}
}

func csponge(a frontend.API, in ...frontend.Variable) frontend.Variable {
	s := [4]frontend.Variable{0, 0, 0, new(big.Int).Mul(big.NewInt(int64(len(in))), two64)}
	for b := 0; b < (len(in)+2)/3; b++ {
		for l := 0; l < 3; l++ {
			if i := 3*b + l; i < len(in) {
				s[l] = a.Add(s[l], in[i])
			}
		}
		cperm(a, &s)
	}
	return s[0]
}
