package main

// Spike driver. go run . kat | toml <dir> | neg <dir> | setup <pay|pay2> <bin|log> <dir> | prove <pay|pay2> <dir> | verify <pay|pay2> <dir>
// One honest spend is built natively here and written to Prover.toml, so the SAME witness runs through the live Noir circuit and bb.
import (
	"bytes"
	"encoding/binary"
	"encoding/hex"
	"fmt"
	"math/big"
	"os"
	"path/filepath"
	"strings"
	"time"

	"github.com/consensys/gnark-crypto/ecc"
	"github.com/consensys/gnark-crypto/kzg"
	"github.com/consensys/gnark-crypto/ecc/bn254/fr"
	"github.com/consensys/gnark/backend/plonk"
	"github.com/consensys/gnark/constraint"
	"github.com/consensys/gnark/frontend"
	"github.com/consensys/gnark/frontend/cs/scs"
	"github.com/consensys/gnark/logger"
	"github.com/consensys/gnark/std/rangecheck"
	"github.com/consensys/gnark/test/unsafekzg"
	"github.com/rs/zerolog"
)

func b(v int64) *big.Int { return big.NewInt(v) }

func fe(v *big.Int) fr.Element { var e fr.Element; e.SetBigInt(v); return e }
func toB(e fr.Element) *big.Int { var o big.Int; e.BigInt(&o); return &o }

func H(in ...*big.Int) *big.Int {
	x := make([]fr.Element, len(in))
	for i := range in {
		x[i] = fe(in[i])
	}
	return toB(sponge(x))
}

func kAt(age int) *big.Int {
	d, err := os.ReadFile(repoFile("reference/phase1-math/k_table.bin"))
	if err != nil {
		panic(err)
	}
	lo := binary.LittleEndian.Uint64(d[16*age:])
	hi := binary.LittleEndian.Uint64(d[16*age+8:])
	v := new(big.Int).Lsh(new(big.Int).SetUint64(hi), 64)
	return v.Add(v, new(big.Int).SetUint64(lo))
}

func repoFile(p string) string {
	if r := os.Getenv("AGC_REPO"); r != "" {
		return filepath.Join(r, p)
	}
	return filepath.Join("..", "..", p)
}

// A deterministic stream of field values, so a run is repeatable.
var ctr int64 = 1000

func rnd() *big.Int { ctr++; return H(b(99), b(ctr)) }
func rndBytes(n int) []byte {
	o := make([]byte, n)
	for i := 0; i < n; i += 31 {
		x := rnd().Bytes()
		copy(o[i:], x)
	}
	return o
}

type W struct {
	Root, Epoch, K, Age, City, Fee, Owed, Null, OutR, OutC, CtR, CtC *big.Int
	Sk, Amount, RIn, Stamp, Index, Rem                               *big.Int
	Path                                                             [depth]*big.Int
	ToPk, V, RTo, Change, RChg                                       *big.Int
	CtRb, CtCb, TagR, TagC                                           []byte
}

func owedRem(amount, k *big.Int) (*big.Int, *big.Int) {
	n := new(big.Int).Sub(scale, k)
	n.Mul(n, amount).Add(n, scaleM1)
	o, r := new(big.Int).QuoRem(n, scale, new(big.Int))
	return o, r
}

func digest(ct, tag []byte) *big.Int {
	all := append(append([]byte{}, ct...), tag...)
	in := []*big.Int{tagCT, b(blob)}
	for i := 0; i < len(all); i += wordB {
		e := i + wordB
		if e > len(all) {
			e = len(all)
		}
		in = append(in, new(big.Int).SetBytes(all[i:e]))
	}
	return H(in...)
}

func up(leaf, index *big.Int, path []*big.Int) *big.Int {
	cur := leaf
	for i := 0; i < depth; i++ {
		if index.Bit(i) == 1 {
			cur = H(tagNode, path[i], cur)
		} else {
			cur = H(tagNode, cur, path[i])
		}
	}
	return cur
}

func honest() *W {
	w := &W{Epoch: b(100), Age: b(14), City: b(1234)}
	w.Stamp = b(86)
	w.K = kAt(14)
	w.Sk, w.RIn, w.ToPk, w.RTo, w.RChg = rnd(), rnd(), rnd(), rnd(), rnd()
	w.Amount = new(big.Int).Mul(b(1000), b(1000000000))
	w.Fee = b(775000)
	w.V = new(big.Int).Mul(b(300), b(1000000000))
	w.Index = new(big.Int).Add(new(big.Int).Lsh(b(1), 39), b(12345))
	for i := range w.Path {
		w.Path[i] = rnd()
	}
	w.CtRb, w.CtCb, w.TagR, w.TagC = rndBytes(ctLen), rndBytes(ctLen), rndBytes(tagLen), rndBytes(tagLen)
	finish(w)
	return w
}

func finish(w *W) {
	w.Owed, w.Rem = owedRem(w.Amount, w.K)
	w.Change = new(big.Int).Sub(w.Amount, new(big.Int).Add(new(big.Int).Add(w.V, w.Owed), w.Fee))
	pk := H(tagPK, w.Sk)
	c := H(tagNote, pk, w.Amount, w.RIn, w.Stamp)
	w.Root = up(c, w.Index, w.Path[:])
	w.Null = H(tagNull, w.Sk, c)
	w.OutR = H(tagNote, w.ToPk, w.V, w.RTo, w.Epoch)
	w.OutC = H(tagNote, pk, w.Change, w.RChg, w.Epoch)
	w.CtR = digest(w.CtRb, w.TagR)
	w.CtC = digest(w.CtCb, w.TagC)
}

func assign(w *W) *Pay {
	p := &Pay{Root: w.Root, Epoch: w.Epoch, K: w.K, Age: w.Age, City: w.City, Fee: w.Fee, Owed: w.Owed, Null: w.Null, OutR: w.OutR, OutC: w.OutC, CtR: w.CtR, CtC: w.CtC,
		Sk: w.Sk, Amount: w.Amount, RIn: w.RIn, Stamp: w.Stamp, Index: w.Index, Rem: w.Rem, ToPk: w.ToPk, V: w.V, RTo: w.RTo, Change: w.Change, RChg: w.RChg}
	for i := range w.Path {
		p.Path[i] = w.Path[i]
	}
	for i := 0; i < ctLen; i++ {
		p.CtRb[i], p.CtCb[i] = int64(w.CtRb[i]), int64(w.CtCb[i])
	}
	for i := 0; i < tagLen; i++ {
		p.TagR[i], p.TagC[i] = int64(w.TagR[i]), int64(w.TagC[i])
	}
	return p
}

func hx(v *big.Int) string { return "\"0x" + v.Text(16) + "\"" }
func dec(v *big.Int) string { return "\"" + v.String() + "\"" }
func bl(x []byte) string {
	s := make([]string, len(x))
	for i, c := range x {
		s[i] = fmt.Sprint(c)
	}
	return "[" + strings.Join(s, ",") + "]"
}
func pl(x []*big.Int) string {
	s := make([]string, len(x))
	for i, c := range x {
		s[i] = hx(c)
	}
	return "[" + strings.Join(s, ",") + "]"
}

func toml(w *W) string {
	var t strings.Builder
	fmt.Fprintf(&t, "[stmt]\nroot=%s\nepoch=%s\nk=%s\nage=%s\ncity=%s\nfee=%s\nowed=%s\nnullifier=%s\nout_recipient=%s\nout_change=%s\nct_recipient=%s\nct_change=%s\n\n",
		hx(w.Root), dec(w.Epoch), dec(w.K), dec(w.Age), dec(w.City), dec(w.Fee), dec(w.Owed), hx(w.Null), hx(w.OutR), hx(w.OutC), hx(w.CtR), hx(w.CtC))
	fmt.Fprintf(&t, "[wit]\nsk=%s\namount=%s\nr_in=%s\nstamp=%s\nindex=%s\npath=%s\nto_pk=%s\nv=%s\nr_to=%s\nchange=%s\nr_chg=%s\nct_recipient=%s\ntag_recipient=%s\nct_change=%s\ntag_change=%s\n",
		hx(w.Sk), dec(w.Amount), hx(w.RIn), dec(w.Stamp), dec(w.Index), pl(w.Path[:]), hx(w.ToPk), dec(w.V), hx(w.RTo), dec(w.Change), hx(w.RChg), bl(w.CtRb), bl(w.TagR), bl(w.CtCb), bl(w.TagC))
	return t.String()
}

// ---- two in ----
type W2 struct {
	Root, Epoch, City, Fee, K1, Age1, Owed1, Null1, K2, Age2, Owed2, Null2, OutR, OutC, CtR, CtC *big.Int
	Sk                                                                                           *big.Int
	A1, R1, S1, I1, Rem1, A2, R2, S2, I2, Rem2                                                   *big.Int
	P1, P2                                                                                       [depth]*big.Int
	ToPk, V, RTo, Change, RChg                                                                   *big.Int
	CtRb, CtCb, TagR, TagC                                                                       []byte
}

func honest2() *W2 {
	w := &W2{Epoch: b(100), City: b(1234), Fee: b(775000), Age1: b(14), Age2: b(3)}
	w.Sk, w.R1, w.R2, w.ToPk, w.RTo, w.RChg = rnd(), rnd(), rnd(), rnd(), rnd(), rnd()
	w.K1, w.K2 = kAt(14), kAt(3)
	w.A1, w.A2 = new(big.Int).Mul(b(600), b(1000000000)), new(big.Int).Mul(b(400), b(1000000000))
	w.S1, w.S2 = b(86), b(97)
	w.I1 = new(big.Int).Add(new(big.Int).Lsh(b(1), 39), b(12344))
	w.I2 = new(big.Int).Add(w.I1, b(1))
	w.V = new(big.Int).Mul(b(900), b(1000000000))
	w.CtRb, w.CtCb, w.TagR, w.TagC = rndBytes(ctLen), rndBytes(ctLen), rndBytes(tagLen), rndBytes(tagLen)
	pk := H(tagPK, w.Sk)
	c1, c2 := H(tagNote, pk, w.A1, w.R1, w.S1), H(tagNote, pk, w.A2, w.R2, w.S2)
	for i := 1; i < depth; i++ {
		w.P1[i] = rnd()
		w.P2[i] = w.P1[i]
	}
	w.P1[0], w.P2[0] = c2, c1
	w.Root = up(c1, w.I1, w.P1[:])
	w.Null1, w.Null2 = H(tagNull, w.Sk, c1), H(tagNull, w.Sk, c2)
	w.Owed1, w.Rem1 = owedRem(w.A1, w.K1)
	w.Owed2, w.Rem2 = owedRem(w.A2, w.K2)
	w.Change = new(big.Int).Add(w.A1, w.A2)
	for _, x := range []*big.Int{w.V, w.Owed1, w.Owed2, w.Fee} {
		w.Change.Sub(w.Change, x)
	}
	w.OutR = H(tagNote, w.ToPk, w.V, w.RTo, w.Epoch)
	w.OutC = H(tagNote, pk, w.Change, w.RChg, w.Epoch)
	w.CtR, w.CtC = digest(w.CtRb, w.TagR), digest(w.CtCb, w.TagC)
	return w
}

func assign2(w *W2) *Pay2 {
	p := &Pay2{Root: w.Root, Epoch: w.Epoch, City: w.City, Fee: w.Fee, K1: w.K1, Age1: w.Age1, Owed1: w.Owed1, Null1: w.Null1, K2: w.K2, Age2: w.Age2, Owed2: w.Owed2, Null2: w.Null2,
		OutR: w.OutR, OutC: w.OutC, CtR: w.CtR, CtC: w.CtC, Sk: w.Sk, ToPk: w.ToPk, V: w.V, RTo: w.RTo, Change: w.Change, RChg: w.RChg}
	p.I1 = In2{Real: 1, Amount: w.A1, RIn: w.R1, Stamp: w.S1, Index: w.I1, Rem: w.Rem1}
	p.I2 = In2{Real: 1, Amount: w.A2, RIn: w.R2, Stamp: w.S2, Index: w.I2, Rem: w.Rem2}
	for i := 0; i < depth; i++ {
		p.I1.Path[i], p.I2.Path[i] = w.P1[i], w.P2[i]
	}
	for i := 0; i < ctLen; i++ {
		p.CtRb[i], p.CtCb[i] = int64(w.CtRb[i]), int64(w.CtCb[i])
	}
	for i := 0; i < tagLen; i++ {
		p.TagR[i], p.TagC[i] = int64(w.TagR[i]), int64(w.TagC[i])
	}
	return p
}

func toml2(w *W2) string {
	var t strings.Builder
	fmt.Fprintf(&t, "[stmt]\nroot=%s\nepoch=%s\ncity=%s\nfee=%s\nk1=%s\nage1=%s\nowed1=%s\nnullifier1=%s\nk2=%s\nage2=%s\nowed2=%s\nnullifier2=%s\nout_recipient=%s\nout_change=%s\nct_recipient=%s\nct_change=%s\n\n",
		hx(w.Root), dec(w.Epoch), dec(w.City), dec(w.Fee), dec(w.K1), dec(w.Age1), dec(w.Owed1), hx(w.Null1), dec(w.K2), dec(w.Age2), dec(w.Owed2), hx(w.Null2), hx(w.OutR), hx(w.OutC), hx(w.CtR), hx(w.CtC))
	fmt.Fprintf(&t, "[wit]\nsk=%s\nto_pk=%s\nv=%s\nr_to=%s\nchange=%s\nr_chg=%s\nct_recipient=%s\ntag_recipient=%s\nct_change=%s\ntag_change=%s\n\n",
		hx(w.Sk), hx(w.ToPk), dec(w.V), hx(w.RTo), dec(w.Change), hx(w.RChg), bl(w.CtRb), bl(w.TagR), bl(w.CtCb), bl(w.TagC))
	fmt.Fprintf(&t, "[wit.in1]\nreal=true\namount=%s\nr_in=%s\nstamp=%s\nindex=%s\npath=%s\n\n", dec(w.A1), hx(w.R1), dec(w.S1), dec(w.I1), pl(w.P1[:]))
	fmt.Fprintf(&t, "[wit.in2]\nreal=true\namount=%s\nr_in=%s\nstamp=%s\nindex=%s\npath=%s\n", dec(w.A2), hx(w.R2), dec(w.S2), dec(w.I2), pl(w.P2[:]))
	return t.String()
}

// ---- range-check methods ----
func checkBin(a frontend.API, v frontend.Variable, bits int) { a.ToBinary(v, bits) }
func checkLog(a frontend.API, v frontend.Variable, bits int) { rangecheck.New(a).Check(v, bits) }

func compile(which, method string) constraint.ConstraintSystem {
	if method == "log" {
		check = checkLog
	} else {
		check = checkBin
	}
	var c frontend.Circuit = &Pay{}
	if which == "pay2" {
		c = &Pay2{}
	}
	ccs, err := frontend.Compile(ecc.BN254.ScalarField(), scs.NewBuilder, c)
	if err != nil {
		panic(err)
	}
	return ccs
}

func witness(which string) (a frontend.Circuit) {
	if which == "pay2" {
		return assign2(honest2())
	}
	return assign(honest())
}

func wr(path string, f func(*bytes.Buffer)) int {
	var bb bytes.Buffer
	f(&bb)
	if err := os.WriteFile(path, bb.Bytes(), 0o644); err != nil {
		panic(err)
	}
	return bb.Len()
}

func main() {
	logger.Set(zerolog.Nop())
	cmd := os.Args[1]
	f := ecc.BN254.ScalarField()
	switch cmd {
	case "g16setup":
		g16(os.Args[2], os.Args[3], true)
	case "g16prove":
		g16(os.Args[2], os.Args[3], false)
	case "kat":
		// README section 3.4's known answer, the same one the node checks bb against.
		got := H(tagNode, b(6), b(7))
		want := "2db4a350d1ff19e553018f4cd5018fb77175f7d4350b5caeb200c73e412e13b7"
		fmt.Printf("node(6,7)=%064x matches README: %v\n", got, fmt.Sprintf("%064x", got) == want)
	case "toml":
		d := os.Args[2]
		os.WriteFile(filepath.Join(d, "Prover.toml"), []byte(toml(honest())), 0o644)
	case "toml2":
		d := os.Args[2]
		os.WriteFile(filepath.Join(d, "Prover.toml"), []byte(toml2(honest2())), 0o644)
	case "neg":
		d := os.Args[2]
		ccs := compile("pay", "bin")
		cases := []struct {
			name string
			mut  func(*W)
		}{
			{"honest", func(*W) {}},
			{"owed_plus_1", func(w *W) { w.Owed = new(big.Int).Add(w.Owed, b(1)); w.Change = new(big.Int).Sub(w.Change, b(1)); w.OutC = H(tagNote, H(tagPK, w.Sk), w.Change, w.RChg, w.Epoch) }},
			{"owed_minus_1", func(w *W) { w.Owed = new(big.Int).Sub(w.Owed, b(1)); w.Change = new(big.Int).Add(w.Change, b(1)); w.OutC = H(tagNote, H(tagPK, w.Sk), w.Change, w.RChg, w.Epoch) }},
			{"mint_v_plus_1", func(w *W) { w.V = new(big.Int).Add(w.V, b(1)); w.OutR = H(tagNote, w.ToPk, w.V, w.RTo, w.Epoch) }},
			{"wrong_root", func(w *W) { w.Root = new(big.Int).Add(w.Root, b(1)) }},
			{"wrong_sibling", func(w *W) { w.Path[7] = new(big.Int).Add(w.Path[7], b(1)) }},
			{"wrong_sk", func(w *W) { w.Sk = new(big.Int).Add(w.Sk, b(1)) }},
			{"wrong_nullifier", func(w *W) { w.Null = new(big.Int).Add(w.Null, b(1)) }},
			{"age_lies", func(w *W) { w.Age = b(13) }},
			{"city_65536", func(w *W) { w.City = b(65536) }},
			{"k_above_scale", func(w *W) { w.K = new(big.Int).Add(scale, b(1)) }},
			{"index_2pow40", func(w *W) { w.Index = new(big.Int).Add(w.Index, new(big.Int).Lsh(b(1), 40)) }},
			{"wrong_ct_byte", func(w *W) { w.CtRb[5] ^= 1 }},
			{"wrong_tag_byte", func(w *W) { w.TagC[0] ^= 1 }},
		}
		for _, c := range cases {
			ctr = 1000
			w := honest()
			c.mut(w)
			wit, _ := frontend.NewWitness(assign(w), f)
			err := ccs.IsSolved(wit)
			fmt.Printf("%-18s gnark accepts: %v\n", c.name, err == nil)
			dir := filepath.Join(d, c.name)
			os.MkdirAll(dir, 0o755)
			os.WriteFile(filepath.Join(dir, "Prover.toml"), []byte(toml(w)), 0o644)
		}
	case "setup":
		which, method, d := os.Args[2], os.Args[3], os.Args[4]
		os.MkdirAll(d, 0o755)
		ccs := compile(which, method)
		var srs, lag kzg.SRS
		var err error
		if os.Getenv("SRS") == "aztec" {
			srs, lag, err = aztecSRS(ccs)
		} else {
			srs, lag, err = unsafekzg.NewSRS(ccs)
		}
		if err != nil {
			panic(err)
		}
		t := time.Now()
		pk, vk, err := plonk.Setup(ccs, srs, lag)
		if err != nil {
			panic(err)
		}
		st := time.Since(t)
		cs := wr(filepath.Join(d, "ccs"), func(o *bytes.Buffer) { ccs.WriteTo(o) })
		ps := wr(filepath.Join(d, "pk"), func(o *bytes.Buffer) { pk.WriteTo(o) })
		vs := wr(filepath.Join(d, "vk"), func(o *bytes.Buffer) { vk.WriteTo(o) })
		wr(filepath.Join(d, "vkraw"), func(o *bytes.Buffer) { vk.WriteRawTo(o) })
		fmt.Printf("%s/%s constraints=%d setup=%v ccs=%d B pk=%d B vk=%d B\n", which, method, ccs.GetNbConstraints(), st, cs, ps, vs)
	case "prove":
		which, d := os.Args[2], os.Args[3]
		t := time.Now()
		ccs := plonk.NewCS(ecc.BN254)
		pk := plonk.NewProvingKey(ecc.BN254)
		cb, _ := os.ReadFile(filepath.Join(d, "ccs"))
		ccs.ReadFrom(bytes.NewReader(cb))
		if os.Getenv("RAWPK") != "" {
			pb, _ := os.ReadFile(filepath.Join(d, "pk.raw"))
			pk.UnsafeReadFrom(bytes.NewReader(pb))
		} else {
			pb, _ := os.ReadFile(filepath.Join(d, "pk"))
			pk.ReadFrom(bytes.NewReader(pb))
		}
		lt := time.Since(t)
		if os.Getenv("METHOD") == "log" {
			check = checkLog
		} else {
			check = checkBin
		}
		wit, _ := frontend.NewWitness(witness(which), f)
		t = time.Now()
		proof, err := plonk.Prove(ccs, pk, wit)
		if err != nil {
			panic(err)
		}
		pt := time.Since(t)
		n := wr(filepath.Join(d, "proof"), func(o *bytes.Buffer) { proof.WriteTo(o) })
		fmt.Printf("load_keys=%v prove=%v proof=%d B\n", lt, pt, n)
	case "mutate":
		// Proof-malleability probe: every byte-level edit of a valid proof, then: does it still parse, and does it still verify?
		which, d := os.Args[2], os.Args[3]
		vb, _ := os.ReadFile(filepath.Join(d, "vk"))
		vk := plonk.NewVerifyingKey(ecc.BN254)
		vk.ReadFrom(bytes.NewReader(vb))
		pb, _ := os.ReadFile(filepath.Join(d, "proof"))
		wit, _ := frontend.NewWitness(witness(which), f, frontend.PublicOnly())
		try := func(name string, edit func([]byte) []byte) {
			m := edit(append([]byte{}, pb...))
			proof := plonk.NewProof(ecc.BN254)
			_, err := proof.ReadFrom(bytes.NewReader(m))
			parsed := err == nil
			verified := false
			func() {
				defer func() { recover() }()
				verified = parsed && plonk.Verify(proof, vk, wit) == nil
			}()
			fmt.Printf("%-44s parses=%-5v verifies=%v\n", name, parsed, verified)
		}
		try("unchanged", func(b []byte) []byte { return b })
		try("trailing byte appended", func(b []byte) []byte { return append(b, 0) })
		// gnark proof layout (WriteTo): 9 compressed points and 7 scalars, with two 4-byte slice counts.
		pts := []int{0, 32, 64, 96, 128, 160, 192, 224, 452}
		scs := []int{260, 292, 324, 356, 388, 420, 484}
		rb := new(big.Int).Set(fr.Modulus())
		pb2 := new(big.Int)
		pb2.SetString("30644e72e131a029b85045b68181585d97816a916871ca8d3c208c16d87cfd47", 16)
		addMod := func(b []byte, off int, k *big.Int, mask byte) bool {
			var v big.Int
			w := append([]byte{}, b[off:off+32]...)
			w[0] &^= mask
			v.SetBytes(w)
			v.Add(&v, k)
			if v.BitLen() > 254 && mask != 0 {
				return false
			}
			vv := v.Bytes()
			if len(vv) > 32 {
				return false
			}
			flags := b[off] & mask
			for i := 0; i < 32; i++ {
				b[off+i] = 0
			}
			copy(b[off+32-len(vv):off+32], vv)
			b[off] |= flags
			return true
		}
		for _, off := range scs {
			off := off
			try(fmt.Sprintf("scalar @%d + r (non-canonical, same value)", off), func(b []byte) []byte { addMod(b, off, rb, 0); return b })
		}
		for _, off := range pts {
			off := off
			{
				probe := append([]byte{}, pb...)
				if addMod(probe, off, pb2, 0xC0) {
					try(fmt.Sprintf("point @%d x + p (non-canonical x)", off), func(b []byte) []byte { addMod(b, off, pb2, 0xC0); return b })
				} else {
					fmt.Printf("%-44s not applicable (x + p overflows the flag bits)\n", fmt.Sprintf("point @%d x + p", off))
				}
			}
			try(fmt.Sprintf("point @%d replaced by -P (flag bit)", off), func(b []byte) []byte { b[off] ^= 0x40; return b })
		}
		try("all-zero proof", func(b []byte) []byte { return make([]byte, len(b)) })
	case "prefix":
		// A 4-byte slice count in gnark's proof format is trusted by the reader. Run under `ulimit -v`.
		d := os.Args[2]
		pb, _ := os.ReadFile(filepath.Join(d, "proof"))
		pb[256], pb[257], pb[258], pb[259] = 0x00, 0x00, 0x00, 0x80 // not what the writer wrote
		binary.BigEndian.PutUint32(pb[256:260], 0x7fffffff)
		proof := plonk.NewProof(ecc.BN254)
		_, err := proof.ReadFrom(bytes.NewReader(pb))
		fmt.Printf("hostile count 0x7fffffff: returned, err=%v\n", err)
	case "pubs":
		// The 12 public inputs as 32-byte big-endian words, for a verifier outside this program.
		which, out := os.Args[2], os.Args[3]
		wit, _ := frontend.NewWitness(witness(which), f, frontend.PublicOnly())
		v := wit.Vector().(fr.Vector)
		var o []byte
		for i := range v {
			bb := v[i].Bytes()
			o = append(o, bb[:]...)
		}
		os.WriteFile(out, o, 0o644)
		fmt.Printf("%d public inputs\n", len(v))
	case "attack":
		switch os.Args[2] {
		case "powers":
			attackPowers(65539)
		case "publics":
			attackPublics(os.Args[3])
		case "groth":
			attackGroth(os.Args[3])
		case "diff":
			attackDiff(os.Args[3])
		case "rawkeys":
			attackRawKeys(os.Args[3], os.Args[4])
		}
	case "verify":
		which, d := os.Args[2], os.Args[3]
		vb, _ := os.ReadFile(filepath.Join(d, "vk"))
		vk := plonk.NewVerifyingKey(ecc.BN254)
		vk.ReadFrom(bytes.NewReader(vb))
		pb, _ := os.ReadFile(filepath.Join(d, "proof"))
		proof := plonk.NewProof(ecc.BN254)
		proof.ReadFrom(bytes.NewReader(pb))
		wit, _ := frontend.NewWitness(witness(which), f, frontend.PublicOnly())
		var ts []time.Duration
		for i := 0; i < 20; i++ {
			t := time.Now()
			if err := plonk.Verify(proof, vk, wit); err != nil {
				panic(err)
			}
			ts = append(ts, time.Since(t))
		}
		fmt.Printf("verify ok; samples %v %v %v; proof=%s...\n", ts[5], ts[10], ts[15], hex.EncodeToString(pb[:8]))
		// A tampered public input must fail.
		if which == "pay" {
			w := honest()
			ctr = 1000
			w = honest()
			w.Owed = new(big.Int).Add(w.Owed, b(1))
			bad, _ := frontend.NewWitness(assign(w), f, frontend.PublicOnly())
			fmt.Printf("tampered owed verifies: %v\n", plonk.Verify(proof, vk, bad) == nil)
		}
	}
}
