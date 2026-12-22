package main

// Story 14.7: the corpus of the TWO-input key for the Rust verifier's second shape. Every verdict is gnark's `Verify`, under the same rules as corpus.txt.
//
//	agc-plonk-oracle corpus2 -keys2 DIR -keys1 DIR -out DIR [-cases1 FILE] [-cases2 FILE]
//
// -keys2 is the output of `agc-plonk setup -circuit two`, -keys1 of `agc-plonk setup` (the one-input key, for the cross-key cases). The output directory gets vk2.bin,
// vk1.bin and corpus2.txt (format below; plonk-verifier/tests/differential2.rs reads it). Gitignored and rebuilt, like corpus.txt.

import (
	"bytes"
	"flag"
	"fmt"
	"os"
	"path/filepath"
	"strings"

	"github.com/consensys/gnark-crypto/ecc"
	"github.com/consensys/gnark-crypto/ecc/bn254/fr"
	"github.com/consensys/gnark/backend"
	"github.com/consensys/gnark/backend/plonk"
	"github.com/consensys/gnark/frontend"

	"agc.local/plonk/keys"
	"agc.local/plonk/payment"
	"agc.local/plonk/payment2"
)

// honestCases2 are the two-input spends the corpus proves (the accept cases of the pair-key circuit's testdata/cases2.json): different ages, cities and owed; the
// same age and city; an input at age 0; adjacent leaves; the first and the last leaf; the maximum amount of both inputs; two zero notes; the handshake trailer (flag 1).
var honestCases2 = []string{
	"valid", "same_age_same_city", "one_input_at_age_zero", "adjacent_leaves", "first_and_last_leaf", "maximum_amounts_of_both_inputs", "zero_notes", "handshake_trailer",
}

func proveWith(ccsPK *keys.Artifacts, a frontend.Circuit) ([]byte, [][]byte) {
	pk, _, ccs, err := ccsPK.Keys()
	if err != nil {
		die("%v", err)
	}
	full, err := frontend.NewWitness(a, ecc.BN254.ScalarField())
	if err != nil {
		die("%v", err)
	}
	pub, err := full.Public()
	if err != nil {
		die("%v", err)
	}
	proof, err := plonk.Prove(ccs, pk, full, backend.WithStatisticalZeroKnowledge())
	if err != nil {
		die("prove: %v", err)
	}
	var buf bytes.Buffer
	if _, err := proof.WriteTo(&buf); err != nil {
		die("%v", err)
	}
	p512, err := Unframe(buf.Bytes())
	if err != nil {
		die("%v", err)
	}
	return p512, publicBytes(pub.Vector().(fr.Vector))
}

func corpus2(args []string) {
	fs := flag.NewFlagSet("corpus2", flag.ExitOnError)
	k2 := fs.String("keys2", "", "directory written by `agc-plonk setup -circuit two`")
	k1 := fs.String("keys1", "", "directory written by `agc-plonk setup`")
	out := fs.String("out", "", "directory to write the corpus to (created)")
	c1 := fs.String("cases1", "testdata/cases.json", "the one-input vector file")
	c2 := fs.String("cases2", "testdata/cases2.json", "the two-input vector file")
	fs.Parse(args)
	if *k2 == "" || *k1 == "" || *out == "" {
		die("corpus2: -keys2, -keys1 and -out are required")
	}
	read := func(dir, n string) []byte {
		b, err := os.ReadFile(filepath.Join(dir, n))
		if err != nil {
			die("%v", err)
		}
		return b
	}
	two := &keys.Artifacts{CCS: read(*k2, "agc_payment2.ccs"), PK: read(*k2, "agc_payment2.pk"), VK: read(*k2, "agc_payment2.vk")}
	one := &keys.Artifacts{CCS: read(*k1, "agc_payment.ccs"), PK: read(*k1, "agc_payment.pk"), VK: read(*k1, "agc_payment.vk")}
	o2, err := NewOracle(two.VK)
	if err != nil {
		die("%v", err)
	}
	o1, err := NewOracle(one.VK)
	if err != nil {
		die("%v", err)
	}
	v2, err := payment2.LoadVectors(*c2)
	if err != nil {
		die("%v", err)
	}
	v1, err := payment.LoadVectors(*c1)
	if err != nil {
		die("%v", err)
	}
	type honest struct {
		name   string
		proof  []byte
		inputs [][]byte
	}
	var hs []honest
	for _, n := range honestCases2 {
		var c *payment2.Case
		for i := range v2.Cases {
			if v2.Cases[i].Name == n {
				c = &v2.Cases[i]
			}
		}
		if c == nil || c.Expect != "accept" {
			die("honest case %q missing or not an accept case in %s", n, *c2)
		}
		p, in := proveWith(two, c.W.Assignment())
		if len(in) != payment2.PublicInputs || !o2.Verdict(p, in) {
			die("%s: gnark refuses its own honest two-input proof", n)
		}
		hs = append(hs, honest{n, p, in})
		fmt.Fprintf(os.Stderr, "honest %s ok\n", n)
	}
	var oneProof []byte
	var oneIn [][]byte
	for i := range v1.Cases {
		if v1.Cases[i].Name == "valid" {
			oneProof, oneIn = proveWith(one, v1.Cases[i].W.Assignment())
		}
	}
	if !o1.Verdict(oneProof, oneIn) {
		die("gnark refuses its own honest one-input proof")
	}
	if err := os.MkdirAll(*out, 0o755); err != nil {
		die("%v", err)
	}
	os.WriteFile(filepath.Join(*out, "vk2.bin"), two.VK, 0o644)
	os.WriteFile(filepath.Join(*out, "vk1.bin"), one.VK, 0o644)

	var w strings.Builder
	fmt.Fprintln(&w, provenanceLine(two.VK)) // Story 18.20 criterion 8: the first line names the maker, the prover pin, the key and the commit
	fmt.Fprintf(&w, "# agc-plonk-oracle corpus2 v1 (the two-input key). Every verdict is gnark v0.16.4's Verify. Bit i of a byte string: byte i/8, mask 0x80>>(i%%8).\n")
	fmt.Fprintf(&w, "# honest <name> <proof 512 B hex> <13 inputs hex, comma separated> <4096 verdicts of the proof's bit flips> <3328 verdicts of the inputs' bit flips>\n")
	fmt.Fprintf(&w, "# case <id> <gnark verdict accept|reject> <asymmetry tag or -> <key one|two> <proof hex or -> <inputs hex comma separated or ->\n")
	fmt.Fprintf(&w, "vk two vk2.bin %s\nvk one vk1.bin %s\n", o2.VKSum(), o1.VKSum())
	for _, h := range hs {
		fmt.Fprintf(&w, "honest %s %x %s %s %s\n", h.name, h.proof, join(h.inputs), o2.ProofFlips(h.proof, h.inputs), o2.InputFlips(h.proof, h.inputs))
		fmt.Fprintf(os.Stderr, "flips %s done\n", h.name)
	}
	n := len(hs)
	add := func(id string, o *Oracle, key string, proof []byte, in [][]byte, asym string) {
		verdict := "reject"
		if o.Verdict(proof, in) {
			verdict = "accept"
		}
		fmt.Fprintf(&w, "case %s %s %s %s %s %s\n", id, verdict, dash(asym), key, hexOrDash(proof), joinOrDash(in))
	}
	clone := func(in [][]byte) [][]byte {
		c := make([][]byte, len(in))
		for i := range in {
			c[i] = append([]byte{}, in[i]...)
		}
		return c
	}
	// the two circuits' proofs under each other's key, in both directions, with their own inputs
	add("one_proof_on_two_key", o2, "two", oneProof, oneIn, "")
	add("two_proof_on_one_key", o1, "one", hs[0].proof, hs[0].inputs, "")
	add("one_proof_on_one_key", o1, "one", oneProof, oneIn, "")
	// a one-input proof with its 10 inputs padded with zeros to 13, under the two key; and the two-input inputs cut to 10 under the one key
	pad := clone(oneIn)
	for len(pad) < payment2.PublicInputs {
		pad = append(pad, make([]byte, 32))
	}
	add("one_proof_padded_inputs_on_two_key", o2, "two", oneProof, pad, "")
	add("two_proof_cut_inputs_on_one_key", o1, "one", hs[0].proof, clone(hs[0].inputs[:payment.PublicInputs]), "")
	// inputs swapped between two honest proofs
	for i := 0; i < n; i++ {
		add(fmt.Sprintf("inputs_swapped_%d_%d", i, (i+1)%n), o2, "two", hs[i].proof, hs[(i+1)%n].inputs, "")
	}
	// the two nullifiers exchanged, and the two tuples exchanged, in the public inputs (positions 1,2 and 6,7 <-> 8,9 zero-based: city_a owed_a <-> city_b owed_b)
	in := clone(hs[0].inputs)
	in[1], in[2] = in[2], in[1]
	add("nullifiers_exchanged", o2, "two", hs[0].proof, in, "")
	in = clone(hs[0].inputs)
	for j := 0; j < 2; j++ {
		in[6+j], in[8+j] = in[8+j], in[6+j]
	}
	add("tuples_exchanged", o2, "two", hs[0].proof, in, "")
	// one claimed value, or one point, replaced by another proof's
	scalarOff := []int{256, 288, 320, 352, 384, 416, 480}
	pointOff := []int{0, 32, 64, 96, 128, 160, 192, 224, 448}
	for j, off := range scalarOff {
		p := append([]byte{}, hs[0].proof...)
		copy(p[off:off+32], hs[1].proof[off:off+32])
		add(fmt.Sprintf("claimed_%d_from_another_proof", j), o2, "two", p, hs[0].inputs, "")
	}
	for j, off := range pointOff {
		p := append([]byte{}, hs[0].proof...)
		copy(p[off:off+32], hs[1].proof[off:off+32])
		add(fmt.Sprintf("point_%d_from_another_proof", j), o2, "two", p, hs[0].inputs, "")
	}
	// lengths, a wrong number of inputs
	for _, l := range []int{0, 1, 255, 511} {
		add(fmt.Sprintf("truncated_%d", l), o2, "two", hs[0].proof[:l], hs[0].inputs, "")
	}
	add("extended_513_zero_byte", o2, "two", append(append([]byte{}, hs[0].proof...), 0), hs[0].inputs, "")
	add("twelve_inputs", o2, "two", hs[0].proof, clone(hs[0].inputs[:12]), "")
	add("fourteen_inputs", o2, "two", hs[0].proof, append(clone(hs[0].inputs), make([]byte, 32)), "")
	pubN, _ := PublicVector(hs[0].inputs)
	verdict := "reject"
	if o2.VerdictNative(Frame(hs[0].proof), pubN) {
		verdict = "accept"
	}
	fmt.Fprintf(&w, "case gnark_native_520 %s %s two %x %s\n", verdict, "length_512_only", Frame(hs[0].proof), join(hs[0].inputs))
	// a public input given as v + r: gnark's reducing reader accepts the alias; the Rust verifier refuses non-canonical inputs
	for k := 0; k < payment2.PublicInputs; k++ {
		c := clone(hs[0].inputs)
		c[k] = AddModulus(c[k], fr.Modulus())
		if c[k] == nil {
			continue
		}
		pub, _ := ReducedVector(c)
		verdict := "reject"
		asym := "-"
		if o2.VerdictNative(Frame(hs[0].proof), pub) {
			verdict, asym = "accept", "input_alias_refused"
		}
		fmt.Fprintf(&w, "case input_%d_plus_r %s %s two %x %s\n", k, verdict, asym, hs[0].proof, join(c))
	}
	if err := os.WriteFile(filepath.Join(*out, "corpus2.txt"), []byte(w.String()), 0o644); err != nil {
		die("%v", err)
	}
	fmt.Printf("corpus2: %d honest proofs, vk2 %s, vk1 %s -> %s\n", len(hs), o2.VKSum(), o1.VKSum(), *out)
}
