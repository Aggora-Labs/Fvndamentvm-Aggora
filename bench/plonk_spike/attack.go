package main

// The room's attacks on the record in docs/design.md section 3.3a. Each prints what it tried and what happened.
import (
	"bytes"
	"crypto/rand"
	"fmt"
	"math/big"
	"os"
	"path/filepath"
	"time"

	"github.com/consensys/gnark-crypto/ecc"
	"github.com/consensys/gnark-crypto/ecc/bn254"
	"github.com/consensys/gnark-crypto/ecc/bn254/fr"
	"github.com/consensys/gnark/backend/groth16"
	groth16_bn254 "github.com/consensys/gnark/backend/groth16/bn254"
	"github.com/consensys/gnark/backend/plonk"
	"github.com/consensys/gnark/frontend"
)

// Attack A: every point used must be the next power of tau. The earlier check only tied point 1 to the G2 point.
func attackPowers(n int) {
	raw, _ := os.ReadFile(filepath.Join(crsDir(), "bn254_g1.dat"))
	g2b, _ := os.ReadFile(filepath.Join(crsDir(), "bn254_g2.dat"))
	pts := make([]bn254.G1Affine, n+1)
	for i := range pts {
		pts[i] = readG1(raw[64*i:])
	}
	var tau bn254.G2Affine
	tau.X.A0.SetBytes(g2b[0:32])
	tau.X.A1.SetBytes(g2b[32:64])
	tau.Y.A0.SetBytes(g2b[64:96])
	tau.Y.A1.SetBytes(g2b[96:128])
	_, _, _, g2 := bn254.Generators()
	check := func(p []bn254.G1Affine, label string) {
		rs := make([]fr.Element, len(p)-1)
		for i := range rs {
			rs[i].SetRandom()
		}
		var lo, hi bn254.G1Affine
		lo.MultiExp(p[:len(p)-1], rs, ecc.MultiExpConfig{})
		hi.MultiExp(p[1:], rs, ecc.MultiExpConfig{})
		ok, err := bn254.PairingCheck([]bn254.G1Affine{hi, negG1(lo)}, []bn254.G2Affine{g2, tau})
		fmt.Printf("A %s: %d consecutive powers, random-combination pairing check: %v (err %v)\n", label, len(p), ok, err)
	}
	check(pts, "real file")
	bad := append([]bn254.G1Affine{}, pts...)
	bad[n/2] = pts[n/2+1] // the check must be able to fail
	check(bad, "one point swapped (control, must be false)")
}

// Attack B: each of the 12 public inputs alone must break verification.
func attackPublics(d string) {
	vb, _ := os.ReadFile(filepath.Join(d, "vk"))
	vk := plonk.NewVerifyingKey(ecc.BN254)
	vk.ReadFrom(bytes.NewReader(vb))
	pb, _ := os.ReadFile(filepath.Join(d, "proof"))
	proof := plonk.NewProof(ecc.BN254)
	proof.ReadFrom(bytes.NewReader(pb))
	f := ecc.BN254.ScalarField()
	ctr = 1000
	base := honest()
	names := []string{"root", "epoch", "k", "age", "city", "fee", "owed", "nullifier", "out_recipient", "out_change", "ct_recipient", "ct_change"}
	get := []func(*W) **big.Int{func(w *W) **big.Int { return &w.Root }, func(w *W) **big.Int { return &w.Epoch }, func(w *W) **big.Int { return &w.K }, func(w *W) **big.Int { return &w.Age }, func(w *W) **big.Int { return &w.City }, func(w *W) **big.Int { return &w.Fee }, func(w *W) **big.Int { return &w.Owed }, func(w *W) **big.Int { return &w.Null }, func(w *W) **big.Int { return &w.OutR }, func(w *W) **big.Int { return &w.OutC }, func(w *W) **big.Int { return &w.CtR }, func(w *W) **big.Int { return &w.CtC }}
	pass := 0
	for i := range names {
		w := *base
		p := get[i](&w)
		*p = new(big.Int).Add(*p, b(1))
		wit, _ := frontend.NewWitness(assign(&w), f, frontend.PublicOnly())
		if plonk.Verify(proof, vk, wit) == nil {
			fmt.Printf("B FAIL: tampered %s still verifies\n", names[i])
			pass++
		}
	}
	w := *base
	wit, _ := frontend.NewWitness(assign(&w), f, frontend.PublicOnly())
	fmt.Printf("B each of 12 public inputs +1: %d verified (must be 0); untouched verifies: %v\n", pass, plonk.Verify(proof, vk, wit) == nil)
}

// Attack D: derive new valid Groth16 proofs with no witness.
func attackGroth(d string) {
	vb, _ := os.ReadFile(filepath.Join(d, "vk"))
	vk := groth16.NewVerifyingKey(ecc.BN254)
	vk.ReadFrom(bytes.NewReader(vb))
	pb, err := os.ReadFile(filepath.Join(d, "proof"))
	if err != nil {
		panic(err)
	}
	pr := groth16.NewProof(ecc.BN254)
	pr.ReadFrom(bytes.NewReader(pb))
	p := pr.(*groth16_bn254.Proof)
	vkk := vk.(*groth16_bn254.VerifyingKey)
	check = checkBin
	ctr = 1000
	wit, _ := frontend.NewWitness(assign(honest()), ecc.BN254.ScalarField(), frontend.PublicOnly())
	fmt.Printf("D original verifies: %v\n", groth16.Verify(p, vk, wit) == nil)
	// (1) negate A and B
	n := *p
	n.Ar.Neg(&p.Ar)
	n.Bs.Neg(&p.Bs)
	var o1, o2 bytes.Buffer
	n.WriteTo(&o1)
	fmt.Printf("D (-A, -B, C), different bytes: %v, verifies: %v\n", !bytes.Equal(o1.Bytes(), pb), groth16.Verify(&n, vk, wit) == nil)
	// (2) full rerandomisation: A' = A/r, B' = rB + s*delta, C' = C + (s/r)A
	rr, _ := rand.Int(rand.Reader, fr.Modulus())
	ss, _ := rand.Int(rand.Reader, fr.Modulus())
	var rinv, rf, sf, sor fr.Element
	rf.SetBigInt(rr)
	sf.SetBigInt(ss)
	rinv.Inverse(&rf)
	sor.Mul(&sf, &rinv)
	var bi1, bi2 big.Int
	rinv.BigInt(&bi1)
	sor.BigInt(&bi2)
	m := *p
	m.Ar.ScalarMultiplication(&p.Ar, &bi1)
	var rB, sD bn254.G2Affine
	rB.ScalarMultiplication(&p.Bs, rr)
	sD.ScalarMultiplication(&vkk.G2.Delta, ss)
	m.Bs.Add(&rB, &sD)
	var sA bn254.G1Affine
	sA.ScalarMultiplication(&p.Ar, &bi2)
	m.Krs.Add(&p.Krs, &sA)
	m.WriteTo(&o2)
	fmt.Printf("D rerandomised with no witness, different bytes: %v, verifies: %v\n", !bytes.Equal(o2.Bytes(), pb), groth16.Verify(&m, vk, wit) == nil)
}

// Attack: boundary values and every-field mutations against the live Noir circuit. Writes one Prover.toml per case.
func attackDiff(d string) {
	ccs := compile("pay", "bin")
	f := ecc.BN254.ScalarField()
	type c struct {
		n string
		h func(*W)
		m func(*W)
	}
	one := func(p func(*W) **big.Int, k *big.Int) func(*W) { return func(w *W) { x := p(w); *x = new(big.Int).Add(*x, k) } }
	set := func(p func(*W) **big.Int, v *big.Int) func(*W) { return func(w *W) { x := p(w); *x = v } }
	max64 := new(big.Int).Sub(scale, b(1))
	var cases []c
	// Honest boundaries: both must accept.
	cases = append(cases,
		c{"h_amount0", func(w *W) { w.Amount, w.V, w.Fee = b(0), b(0), b(0) }, nil},
		c{"h_amountMax", func(w *W) { w.Amount = max64 }, nil},
		c{"h_v0", func(w *W) { w.V = b(0) }, nil},
		c{"h_fee0", func(w *W) { w.Fee = b(0) }, nil},
		c{"h_age0", func(w *W) { w.Age, w.K, w.Stamp = b(0), kAt(0), w.Epoch }, nil},
		c{"h_age1000", func(w *W) { w.Age, w.K, w.Stamp, w.Epoch = b(1000), kAt(1000), b(5), b(1005) }, nil},
		c{"h_epochMax", func(w *W) { w.Epoch = b(4294967295); w.Stamp = new(big.Int).Sub(w.Epoch, w.Age) }, nil},
		c{"h_stamp0", func(w *W) { w.Stamp = b(0); w.Epoch = w.Age }, nil},
		c{"h_city0", func(w *W) { w.City = b(0) }, nil},
		c{"h_city65535", func(w *W) { w.City = b(65535) }, nil},
		c{"h_index0", func(w *W) { w.Index = b(0) }, nil},
		c{"h_indexMax", func(w *W) { w.Index = new(big.Int).Sub(new(big.Int).Lsh(b(1), 40), b(1)) }, nil},
		c{"h_sk0", func(w *W) { w.Sk = b(0) }, nil},
		c{"h_skMax", func(w *W) { w.Sk = new(big.Int).Sub(fr.Modulus(), b(1)) }, nil},
		c{"h_r0", func(w *W) { w.RIn, w.RTo, w.RChg = b(0), b(0), b(0) }, nil},
		c{"h_bytes0", func(w *W) { w.CtRb, w.TagR = make([]byte, ctLen), make([]byte, tagLen) }, nil},
		c{"h_bytes255", func(w *W) { w.CtCb = bytes.Repeat([]byte{255}, ctLen); w.TagC = bytes.Repeat([]byte{255}, tagLen) }, nil},
		c{"h_changeAll0", func(w *W) { // spend everything but owed and fee to the recipient
			o, _ := owedRem(w.Amount, w.K)
			w.V = new(big.Int).Sub(new(big.Int).Sub(w.Amount, o), w.Fee)
		}, nil},
	)
	fields := map[string]func(*W) **big.Int{"root": func(w *W) **big.Int { return &w.Root }, "epoch": func(w *W) **big.Int { return &w.Epoch }, "k": func(w *W) **big.Int { return &w.K }, "age": func(w *W) **big.Int { return &w.Age }, "city": func(w *W) **big.Int { return &w.City }, "fee": func(w *W) **big.Int { return &w.Fee }, "owed": func(w *W) **big.Int { return &w.Owed }, "null": func(w *W) **big.Int { return &w.Null }, "outR": func(w *W) **big.Int { return &w.OutR }, "outC": func(w *W) **big.Int { return &w.OutC }, "ctR": func(w *W) **big.Int { return &w.CtR }, "ctC": func(w *W) **big.Int { return &w.CtC }, "sk": func(w *W) **big.Int { return &w.Sk }, "amount": func(w *W) **big.Int { return &w.Amount }, "rIn": func(w *W) **big.Int { return &w.RIn }, "stamp": func(w *W) **big.Int { return &w.Stamp }, "index": func(w *W) **big.Int { return &w.Index }, "toPk": func(w *W) **big.Int { return &w.ToPk }, "v": func(w *W) **big.Int { return &w.V }, "rTo": func(w *W) **big.Int { return &w.RTo }, "change": func(w *W) **big.Int { return &w.Change }, "rChg": func(w *W) **big.Int { return &w.RChg }}
	for n, p := range fields {
		cases = append(cases, c{"m_" + n + "_p1", nil, one(p, b(1))}, c{"m_" + n + "_m1", nil, one(p, b(-1))})
	}
	for _, n := range []string{"amount", "v", "change", "fee", "owed", "index"} {
		cases = append(cases, c{"m_" + n + "_2p64", nil, set(fields[n], scale)})
	}
	for _, n := range []string{"epoch", "age", "stamp"} {
		cases = append(cases, c{"m_" + n + "_2p32", nil, set(fields[n], new(big.Int).Lsh(b(1), 32))})
	}
	cases = append(cases, c{"m_k_2p128", nil, set(fields["k"], new(big.Int).Lsh(b(1), 128))})
	for i := 0; i < depth; i += 13 {
		i := i
		cases = append(cases, c{fmt.Sprintf("m_path%d", i), nil, func(w *W) { w.Path[i] = new(big.Int).Add(w.Path[i], b(1)) }})
	}
	// Consistent minting attempts: outputs recomputed, conservation off by a field wrap.
	cases = append(cases, c{"m_v_wrap", nil, func(w *W) {
		w.V = new(big.Int).Add(w.V, fr.Modulus())
		w.OutR = H(tagNote, w.ToPk, w.V, w.RTo, w.Epoch)
	}}, c{"m_change_negative", nil, func(w *W) {
		w.Change = new(big.Int).Sub(fr.Modulus(), b(5))
		w.V = new(big.Int).Add(w.V, new(big.Int).Add(w.Change, b(0)))
		w.OutC = H(tagNote, H(tagPK, w.Sk), w.Change, w.RChg, w.Epoch)
	}})
	// k is public and the node checks it against the table (README), so k +/- 1 with a recomputed remainder must pass BOTH.
	recompute := func(delta int64) func(*W) {
		return func(w *W) {
			w.K = new(big.Int).Add(w.K, b(delta))
			_, w.Rem = owedRem(w.Amount, w.K)
		}
	}
	cases = append(cases, c{"m_k_p1_rem_recomputed", nil, recompute(1)}, c{"m_k_m1_rem_recomputed", nil, recompute(-1)})
	cases = append(cases, c{"h_age1000_small_v", func(w *W) { w.Age, w.K, w.Stamp, w.Epoch, w.V, w.Fee = b(1000), kAt(1000), b(5), b(1005), b(1000), b(1000) }, nil})
	// A remainder other than the true one must fail in gnark, where it is a witness and not a hint.
	cases = append(cases, c{"g_rem_p1", nil, func(w *W) { w.Rem = new(big.Int).Add(w.Rem, b(1)) }}, c{"g_rem_m1", nil, func(w *W) { w.Rem = new(big.Int).Sub(w.Rem, b(1)) }})
	for _, c0 := range cases {
		ctr = 1000
		w := honest()
		if c0.h != nil {
			c0.h(w)
			finish(w)
		}
		if c0.m != nil {
			c0.m(w)
		}
		var res bool
		func() {
			defer func() {
				if recover() != nil {
					res = false
				}
			}()
			wit, err := frontend.NewWitness(assign(w), f)
			res = err == nil && ccs.IsSolved(wit) == nil
		}()
		fmt.Printf("%s %v\n", c0.n, res)
		dir := filepath.Join(d, c0.n)
		os.MkdirAll(dir, 0o755)
		os.WriteFile(filepath.Join(dir, "Prover.toml"), []byte(toml(w)), 0o644)
	}
}

// Raw key formats: how much of the load time is decompression?
func attackRawKeys(d, kind string) {
	t := time.Now()
	if kind == "plonk" {
		pk := plonk.NewProvingKey(ecc.BN254)
		pb, _ := os.ReadFile(filepath.Join(d, "pk"))
		pk.ReadFrom(bytes.NewReader(pb))
		fmt.Printf("plonk compressed pk %d B load %v\n", len(pb), time.Since(t))
		var o bytes.Buffer
		pk.WriteRawTo(&o)
		os.WriteFile(filepath.Join(d, "pk.raw"), o.Bytes(), 0o644)
		t = time.Now()
		pk2 := plonk.NewProvingKey(ecc.BN254)
		pk2.UnsafeReadFrom(bytes.NewReader(o.Bytes()))
		fmt.Printf("plonk raw pk %d B load %v\n", o.Len(), time.Since(t))
		return
	}
	pk := groth16.NewProvingKey(ecc.BN254)
	pb, _ := os.ReadFile(filepath.Join(d, "pk"))
	pk.ReadFrom(bytes.NewReader(pb))
	fmt.Printf("groth16 compressed pk %d B load %v\n", len(pb), time.Since(t))
	var o bytes.Buffer
	pk.WriteRawTo(&o)
	os.WriteFile(filepath.Join(d, "pk.raw"), o.Bytes(), 0o644)
	t = time.Now()
	pk2 := groth16.NewProvingKey(ecc.BN254)
	pk2.UnsafeReadFrom(bytes.NewReader(o.Bytes()))
	fmt.Printf("groth16 raw pk %d B load %v\n", o.Len(), time.Since(t))
}
