package main

// A line-by-line port of circuits/payment/src/main.nr, for measurement. A dated spike, NOT AGC code, and not reviewed (I-9).
import (
	"math/big"

	"github.com/consensys/gnark/frontend"
)

const (
	depth  = 40
	ctLen  = 88
	tagLen = 32
	blob   = ctLen + tagLen
	wordB  = 31
	words  = (blob + wordB - 1) / wordB
)

func hexB(s string) *big.Int { b, _ := new(big.Int).SetString(s, 16); return b }

var (
	tagPK    = hexB("4147432f76312f706b")
	tagNote  = hexB("4147432f76312f6e6f7465")
	tagNode  = hexB("4147432f76312f6e6f6465")
	tagNull  = hexB("4147432f76312f6e756c6c6966696572")
	tagCT    = hexB("4147432f76312f63697068657274657874")
	scale    = new(big.Int).Lsh(big.NewInt(1), 64)
	scaleM1  = new(big.Int).Sub(scale, big.NewInt(1))
)

// rng checks a value fits `bits` bits, as Noir's typed integers do. `check` is swapped to measure the two range-check methods.
var check func(a frontend.API, v frontend.Variable, bits int)

func ctDigest(a frontend.API, ct []frontend.Variable, tag []frontend.Variable) frontend.Variable {
	w := make([]frontend.Variable, words)
	for i := range w {
		w[i] = 0
	}
	all := append(append([]frontend.Variable{}, ct...), tag...)
	for i, b := range all {
		check(a, b, 8)
		w[i/wordB] = a.Add(a.Mul(w[i/wordB], 256), b)
	}
	in := append([]frontend.Variable{tagCT, blob}, w...)
	return csponge(a, in...)
}

func merkle(a frontend.API, leaf frontend.Variable, index frontend.Variable, path []frontend.Variable) frontend.Variable {
	bits := a.ToBinary(index, depth)
	cur := leaf
	for i := 0; i < depth; i++ {
		l := a.Select(bits[i], path[i], cur)
		r := a.Add(cur, path[i])
		r = a.Sub(r, l) // the other one, cheaper than a second Select
		cur = csponge(a, tagNode, l, r)
	}
	return cur
}

func owedHolds(a frontend.API, amount, k, owed, rem frontend.Variable) {
	check(a, a.Sub(scale, k), 65) // k <= 2^64
	num := a.Add(a.Mul(amount, a.Sub(scale, k)), scaleM1)
	a.AssertIsEqual(num, a.Add(a.Mul(owed, scale), rem))
}

// One in, two out: the live circuit.
type Pay struct {
	Root, Epoch, K, Age, City, Fee, Owed, Null, OutR, OutC, CtR, CtC frontend.Variable `gnark:",public"`
	Sk, Amount, RIn, Stamp, Index, Rem                               frontend.Variable
	Path                                                             [depth]frontend.Variable
	ToPk, V, RTo, Change, RChg                                       frontend.Variable
	CtRb, CtCb                                                       [ctLen]frontend.Variable
	TagR, TagC                                                       [tagLen]frontend.Variable
}

func (c *Pay) Define(a frontend.API) error {
	check(a, c.Epoch, 32)
	check(a, c.K, 128)
	check(a, c.Age, 32)
	check(a, c.City, 16) // covers u32 and the bound 65,536
	check(a, c.Fee, 64)
	check(a, c.Owed, 64)
	for _, v := range []frontend.Variable{c.Amount, c.Index, c.V, c.Change, c.Rem} {
		check(a, v, 64)
	}
	check(a, c.Stamp, 32)
	pk := csponge(a, tagPK, c.Sk)
	cIn := csponge(a, tagNote, pk, c.Amount, c.RIn, c.Stamp)
	a.AssertIsEqual(merkle(a, cIn, c.Index, c.Path[:]), c.Root)
	a.AssertIsEqual(csponge(a, tagNull, c.Sk, cIn), c.Null)
	a.AssertIsEqual(a.Add(c.Stamp, c.Age), c.Epoch)
	owedHolds(a, c.Amount, c.K, c.Owed, c.Rem)
	a.AssertIsEqual(c.Amount, a.Add(c.V, c.Change, c.Owed, c.Fee))
	a.AssertIsEqual(csponge(a, tagNote, c.ToPk, c.V, c.RTo, c.Epoch), c.OutR)
	a.AssertIsEqual(csponge(a, tagNote, pk, c.Change, c.RChg, c.Epoch), c.OutC)
	a.AssertIsEqual(ctDigest(a, c.CtRb[:], c.TagR[:]), c.CtR)
	a.AssertIsEqual(ctDigest(a, c.CtCb[:], c.TagC[:]), c.CtC)
	return nil
}

// Two in, two out, with a padding input, the port of bench/note_merge_pricing/variants/two_in_two_out.nr.
type In2 struct {
	Real, Amount, RIn, Stamp, Index, Rem frontend.Variable
	Path                                 [depth]frontend.Variable
}
type Pay2 struct {
	Root, Epoch, City, Fee, K1, Age1, Owed1, Null1, K2, Age2, Owed2, Null2, OutR, OutC, CtR, CtC frontend.Variable `gnark:",public"`
	Sk                                                                                           frontend.Variable
	I1, I2                                                                                       In2
	ToPk, V, RTo, Change, RChg                                                                   frontend.Variable
	CtRb, CtCb                                                                                   [ctLen]frontend.Variable
	TagR, TagC                                                                                   [tagLen]frontend.Variable
}

func spendIn(a frontend.API, sk, pk frontend.Variable, i *In2, root, epoch, k, age, owed, nf frontend.Variable) {
	a.AssertIsBoolean(i.Real)
	for _, v := range []frontend.Variable{i.Amount, i.Index, i.Rem} {
		check(a, v, 64)
	}
	check(a, i.Stamp, 32)
	check(a, age, 32)
	check(a, k, 128)
	check(a, owed, 64)
	c := csponge(a, tagNote, pk, i.Amount, i.RIn, i.Stamp)
	a.AssertIsEqual(a.Mul(a.Sub(1, i.Real), i.Amount), 0)
	a.AssertIsEqual(a.Mul(i.Real, a.Sub(merkle(a, c, i.Index, i.Path[:]), root)), 0)
	a.AssertIsEqual(csponge(a, tagNull, sk, c), nf)
	a.AssertIsEqual(a.Add(i.Stamp, age), epoch)
	owedHolds(a, i.Amount, k, owed, i.Rem)
}

func (c *Pay2) Define(a frontend.API) error {
	check(a, c.Epoch, 32)
	check(a, c.City, 16)
	check(a, c.Fee, 64)
	for _, v := range []frontend.Variable{c.V, c.Change} {
		check(a, v, 64)
	}
	pk := csponge(a, tagPK, c.Sk)
	spendIn(a, c.Sk, pk, &c.I1, c.Root, c.Epoch, c.K1, c.Age1, c.Owed1, c.Null1)
	spendIn(a, c.Sk, pk, &c.I2, c.Root, c.Epoch, c.K2, c.Age2, c.Owed2, c.Null2)
	a.AssertIsDifferent(c.Null1, c.Null2)
	a.AssertIsEqual(a.Add(c.I1.Amount, c.I2.Amount), a.Add(c.V, c.Change, c.Owed1, c.Owed2, c.Fee))
	a.AssertIsEqual(csponge(a, tagNote, c.ToPk, c.V, c.RTo, c.Epoch), c.OutR)
	a.AssertIsEqual(csponge(a, tagNote, pk, c.Change, c.RChg, c.Epoch), c.OutC)
	a.AssertIsEqual(ctDigest(a, c.CtRb[:], c.TagR[:]), c.CtR)
	a.AssertIsEqual(ctDigest(a, c.CtCb[:], c.TagC[:]), c.CtC)
	return nil
}
