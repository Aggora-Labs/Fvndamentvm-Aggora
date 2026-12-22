// agc-plonk: the setup tool and a measurement for AGC's PLONK payment circuit (Story 14.4). `[CANDIDATE]`: nothing here clears I-9.
//
//	agc-plonk setup   -out DIR [-crs DIR]    check the pinned Ignition files, make agc_payment.{ccs,pk,vk} + SHA256SUMS in DIR
//	agc-plonk verdicts [-cases FILE]                      print "name accept|refuse" for every case, from the compiled constraint system (parity.py reads it)
//	agc-plonk measure -keys DIR [-cases FILE] [-runs N]   prove and verify the "valid" case with the keys in DIR, print sizes and times
//
// `setup` is the only way the keys are made. It reads the setup from -crs (default $AGC_CRS_DIR, else ~/.bb-crs), refuses any file that is
// not the pinned one (naming the check), and writes nothing it did not derive from those bytes and the circuit. It never writes the SRS.
package main

import (
	"bytes"
	"flag"
	"fmt"
	"os"
	"path/filepath"
	"runtime"
	"time"

	"github.com/consensys/gnark-crypto/ecc"
	"github.com/consensys/gnark/backend"
	"github.com/consensys/gnark/backend/plonk"
	"github.com/consensys/gnark/frontend"
	"github.com/consensys/gnark/logger"
	"github.com/rs/zerolog"

	"agc.local/plonk/keys"
	"agc.local/plonk/payment"
	"agc.local/plonk/payment2"
	"agc.local/plonk/srs"
)

func die(f string, a ...any) {
	fmt.Fprintf(os.Stderr, "agc-plonk: "+f+"\n", a...)
	os.Exit(1)
}

func main() {
	logger.Set(zerolog.Nop()) // gnark logs every proof at info level
	if len(os.Args) < 2 {
		die("usage: agc-plonk setup|measure ...")
	}
	switch os.Args[1] {
	case "setup":
		setup(os.Args[2:])
	case "measure":
		measure(os.Args[2:])
	case "verdicts":
		verdicts(os.Args[2:])
	default:
		die("unknown command %q", os.Args[1])
	}
}

// pins reads toolchain/pins.env, found above the working directory: no flag and no environment variable names another file (Story 16.11).
func pins() srs.Pins {
	file, err := srs.FindPins()
	if err != nil {
		die("%v", err)
	}
	m, err := srs.ReadPins(file)
	if err != nil {
		die("%v", err)
	}
	p, err := srs.SetupPins(m)
	if err != nil {
		die("%v", err)
	}
	return p
}

func setup(args []string) {
	fs := flag.NewFlagSet("setup", flag.ExitOnError)
	out := fs.String("out", "", "directory to write the keys to (created)")
	crs := fs.String("crs", srs.CRSDir(), "directory holding bn254_g1.dat and bn254_g2.dat")
	which := fs.String("circuit", "one", "the circuit: one (agc_payment.*) or two (agc_payment2.*, Story 14.7)")
	fs.Parse(args)
	if *out == "" {
		die("setup: -out is required")
	}
	c, ok := keys.ByName(*which)
	if !ok {
		die("setup: -circuit is one or two")
	}
	t := time.Now()
	a, err := keys.BuildFor(c, *crs, pins())
	if err != nil {
		die("%v", err)
	}
	if err := a.Write(*out); err != nil {
		die("%v", err)
	}
	fmt.Printf("constraints %d, public inputs %d, domain %d, powers of tau %d (%s)\n", a.Constraints, a.Public, a.Domain, a.Powers, time.Since(t).Round(time.Millisecond))
	fmt.Printf("ccs %d B  sha256 %s\npk  %d B  sha256 %s\nvk  %d B  sha256 %s\n", len(a.CCS), keys.FileSum(a.CCS), len(a.PK), keys.FileSum(a.PK), len(a.VK), keys.FileSum(a.VK))
}

func measure(args []string) {
	fs := flag.NewFlagSet("measure", flag.ExitOnError)
	dir := fs.String("keys", "", "directory written by `setup`")
	cases := fs.String("cases", "testdata/cases.json", "the vector file")
	runs := fs.Int("runs", 5, "proofs to make")
	which := fs.String("circuit", "one", "the circuit: one or two (Story 14.7)")
	fs.Parse(args)
	circ, ok := keys.ByName(*which)
	if !ok {
		die("measure: -circuit is one or two")
	}
	if *which == "two" && *cases == "testdata/cases.json" {
		*cases = "testdata/cases2.json"
	}
	if *dir == "" {
		die("measure: -keys is required")
	}
	read := func(n string) []byte {
		b, err := os.ReadFile(filepath.Join(*dir, n))
		if err != nil {
			die("%v", err)
		}
		return b
	}
	t := time.Now()
	a := &keys.Artifacts{CCS: read(circ.File + ".ccs"), PK: read(circ.File + ".pk"), VK: read(circ.File + ".vk")}
	pk, vk, ccs, err := a.Keys()
	if err != nil {
		die("%v", err)
	}
	load := time.Since(t)
	if *runs < 1 {
		die("measure: -runs must be at least 1")
	}
	var assignment frontend.Circuit
	if *which == "two" {
		v, err := payment2.LoadVectors(*cases)
		if err != nil {
			die("%v", err)
		}
		for i := range v.Cases {
			if v.Cases[i].Name == "valid" {
				assignment = v.Cases[i].W.Assignment()
			}
		}
	} else {
		v, err := payment.LoadVectors(*cases)
		if err != nil {
			die("%v", err)
		}
		for i := range v.Cases {
			if v.Cases[i].Name == "valid" {
				assignment = v.Cases[i].W.Assignment()
			}
		}
	}
	if assignment == nil {
		die("measure: %s has no case named \"valid\"", *cases)
	}
	full, err := frontend.NewWitness(assignment, ecc.BN254.ScalarField())
	if err != nil {
		die("%v", err)
	}
	pub, err := full.Public()
	if err != nil {
		die("public witness: %v", err)
	}
	fmt.Printf("%s, GOMAXPROCS %d; constraints %d, domain %d; ccs %d B, pk %d B, vk %d B; key load %v\n", runtime.Version(), runtime.GOMAXPROCS(0),
		ccs.GetNbConstraints(), map[string]int{"one": 1 << 16, "two": 1 << 17}[*which], len(a.CCS), len(a.PK), len(a.VK), load.Round(time.Millisecond))
	var proof plonk.Proof
	for i := 0; i < *runs; i++ {
		t := time.Now()
		proof, err = plonk.Prove(ccs, pk, full, backend.WithStatisticalZeroKnowledge())
		if err != nil {
			die("prove: %v", err)
		}
		fmt.Printf("prove %d: %v\n", i+1, time.Since(t).Round(time.Millisecond))
	}
	var pb bytes.Buffer
	if _, err := proof.WriteTo(&pb); err != nil {
		die("write proof: %v", err)
	}
	var vt []time.Duration
	for i := 0; i < 20; i++ {
		t := time.Now()
		if err := plonk.Verify(proof, vk, pub); err != nil {
			die("verify: %v", err)
		}
		vt = append(vt, time.Since(t))
	}
	fmt.Printf("proof %d B as gnark writes it (%d B without its two slice counts); verify (20 runs) %v ... %v\n", pb.Len(), pb.Len()-8, vt[1], vt[19])
}

func verdicts(args []string) {
	fs := flag.NewFlagSet("verdicts", flag.ExitOnError)
	cases := fs.String("cases", "testdata/cases.json", "the vector file")
	fs.Parse(args)
	ccs, err := payment.Compile()
	if err != nil {
		die("%v", err)
	}
	v, err := payment.LoadVectors(*cases)
	if err != nil {
		die("%v", err)
	}
	for _, c := range v.Cases {
		wit, err := frontend.NewWitness(c.W.Assignment(), ecc.BN254.ScalarField())
		verdict := "refuse"
		if err == nil && ccs.IsSolved(wit) == nil {
			verdict = "accept"
		}
		fmt.Printf("%s %s\n", c.Name, verdict)
	}
}
