package main

// Groth16 on the same Define(), for measurement only. Test setup: its toxic waste is known, which is exactly what design section 3.3 forbids at genesis.
import (
	"bytes"
	"fmt"
	"os"
	"path/filepath"
	"time"

	"github.com/consensys/gnark-crypto/ecc"
	"github.com/consensys/gnark/backend/groth16"
	"github.com/consensys/gnark/frontend"
	"github.com/consensys/gnark/frontend/cs/r1cs"
)

func g16(which, d string, doSetup bool) {
	f := ecc.BN254.ScalarField()
	check = checkBin
	var c frontend.Circuit = &Pay{}
	if which == "pay2" {
		c = &Pay2{}
	}
	if doSetup {
		os.MkdirAll(d, 0o755)
		ccs, err := frontend.Compile(f, r1cs.NewBuilder, c)
		if err != nil {
			panic(err)
		}
		pk, vk, err := groth16.Setup(ccs)
		if err != nil {
			panic(err)
		}
		a := wr(filepath.Join(d, "ccs"), func(o *bytes.Buffer) { ccs.WriteTo(o) })
		p := wr(filepath.Join(d, "pk"), func(o *bytes.Buffer) { pk.WriteTo(o) })
		v := wr(filepath.Join(d, "vk"), func(o *bytes.Buffer) { vk.WriteTo(o) })
		fmt.Printf("groth16 %s constraints=%d ccs=%d B pk=%d B vk=%d B\n", which, ccs.GetNbConstraints(), a, p, v)
		return
	}
	t := time.Now()
	ccs := groth16.NewCS(ecc.BN254)
	pk := groth16.NewProvingKey(ecc.BN254)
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
	wit, _ := frontend.NewWitness(witness(which), f)
	t = time.Now()
	proof, err := groth16.Prove(ccs, pk, wit)
	if err != nil {
		panic(err)
	}
	pt := time.Since(t)
	n := wr(filepath.Join(d, "proof"), func(o *bytes.Buffer) { proof.WriteTo(o) })
	vb, _ := os.ReadFile(filepath.Join(d, "vk"))
	vk := groth16.NewVerifyingKey(ecc.BN254)
	vk.ReadFrom(bytes.NewReader(vb))
	pub, _ := wit.Public()
	t = time.Now()
	err = groth16.Verify(proof, vk, pub)
	fmt.Printf("load_keys=%v prove=%v verify=%v ok=%v proof=%d B\n", lt, pt, time.Since(t), err == nil, n)
}
