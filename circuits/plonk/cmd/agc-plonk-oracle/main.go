// agc-plonk-oracle: the corpus writer for the Rust verifier (Story 14.5). `[CANDIDATE]`: nothing here clears I-9.
//
//	agc-plonk-oracle corpus -keys DIR -out DIR [-cases FILE]
//	agc-plonk-oracle serve -vk FILE      (Story 18.21: one request per line in, gnark's verdict per line out; serve.go)
//
// DIR for -keys is the output of `agc-plonk setup` (agc_payment.{ccs,pk,vk}). The output directory gets:
//
//	vk.bin, vk_toy.bin   the payment key (a copy) and the key of a small unrelated circuit with 10 public inputs (made with a throwaway tau)
//	corpus.txt           one line per record; plonk-verifier/tests/ reads it (format: see writeCorpus)
//
// Honest proofs are made by gnark's own prover (random blinding: two runs give different bytes), and EVERY verdict in the corpus is gnark's own
// `Verify`. The corpus and the keys are .gitignored: they are rebuilt, not committed (the Rust tests fail naming this command if they are absent).
package main

import (
	"bytes"
	"flag"
	"fmt"
	"math/big"
	"os"
	"path/filepath"
	"strings"

	"github.com/consensys/gnark-crypto/ecc"
	"github.com/consensys/gnark-crypto/ecc/bn254"
	"github.com/consensys/gnark-crypto/ecc/bn254/fr"
	kzgbn "github.com/consensys/gnark-crypto/ecc/bn254/kzg"
	"github.com/consensys/gnark/backend"
	"github.com/consensys/gnark/backend/plonk"
	"github.com/consensys/gnark/frontend"
	"github.com/consensys/gnark/frontend/cs/scs"
	"github.com/consensys/gnark/logger"
	"github.com/rs/zerolog"

	"agc.local/plonk/keys"
	"agc.local/plonk/payment"
)

func die(f string, a ...any) {
	fmt.Fprintf(os.Stderr, "agc-plonk-oracle: "+f+"\n", a...)
	os.Exit(1)
}

// honestCases are the spends the corpus proves (the accept cases of the pair-key circuit's testdata/cases.json): the ordinary one, a zero-age spend that owes
// nothing, the largest note, the worked example, the handshake-trailer one (flag 1), the last city, a zero note, and the oldest age in the table.
var honestCases = []string{
	"valid",
	"age_0_owes_nothing",
	"largest_note",
	"worked_example_owes_58377194",
	"handshake_trailer",
	"city_65535",
	"zero_note",
	"age_7909",
}

func main() {
	logger.Set(zerolog.Nop())
	if len(os.Args) >= 2 && os.Args[1] == "verify" { // Story 18.20: gnark's verdict on proofs given as text (verify.go)
		os.Exit(verifyCommand(os.Args[2:], os.Stdin, os.Stdout, os.Stderr))
	}
	if len(os.Args) >= 2 && os.Args[1] == "corpus2" {
		corpus2(os.Args[2:])
		return
	}
	if len(os.Args) >= 2 && os.Args[1] == "serve" { // Story 18.21: the live oracle (serve.go)
		serve(os.Args[2:])
		return
	}
	if len(os.Args) < 2 || os.Args[1] != "corpus" {
		die("usage: agc-plonk-oracle corpus -keys DIR -out DIR [-cases FILE] | corpus2 -keys2 DIR -keys1 DIR -out DIR | serve -vk FILE | verify -circuit one|two -vk FILE < lines")
	}
	fs := flag.NewFlagSet("corpus", flag.ExitOnError)
	keysDir := fs.String("keys", "", "directory written by `agc-plonk setup`")
	out := fs.String("out", "", "directory to write the corpus to (created)")
	cases := fs.String("cases", "testdata/cases.json", "the vector file")
	fs.Parse(os.Args[2:])
	if *keysDir == "" || *out == "" {
		die("corpus: -keys and -out are required")
	}
	read := func(n string) []byte {
		b, err := os.ReadFile(filepath.Join(*keysDir, n))
		if err != nil {
			die("%v", err)
		}
		return b
	}
	a := &keys.Artifacts{CCS: read("agc_payment.ccs"), PK: read("agc_payment.pk"), VK: read("agc_payment.vk")}
	pk, _, ccs, err := a.Keys()
	if err != nil {
		die("%v", err)
	}
	main, err := NewOracle(a.VK)
	if err != nil {
		die("%v", err)
	}
	v, err := payment.LoadVectors(*cases)
	if err != nil {
		die("%v", err)
	}
	byName := map[string]*payment.Case{}
	for i := range v.Cases {
		byName[v.Cases[i].Name] = &v.Cases[i]
	}

	type honest struct {
		name   string
		proof  []byte
		inputs [][]byte
	}
	var hs []honest
	for _, n := range honestCases {
		c := byName[n]
		if c == nil || c.Expect != "accept" {
			die("honest case %q missing or not an accept case in %s", n, *cases)
		}
		full, err := frontend.NewWitness(c.W.Assignment(), ecc.BN254.ScalarField())
		if err != nil {
			die("%s: %v", n, err)
		}
		pub, err := full.Public()
		if err != nil {
			die("%s: %v", n, err)
		}
		proof, err := plonk.Prove(ccs, pk, full, backend.WithStatisticalZeroKnowledge())
		if err != nil {
			die("%s: prove: %v", n, err)
		}
		var buf bytes.Buffer
		if _, err := proof.WriteTo(&buf); err != nil {
			die("%s: %v", n, err)
		}
		p512, err := Unframe(buf.Bytes())
		if err != nil {
			die("%s: %v", n, err)
		}
		in := publicBytes(pub.Vector().(fr.Vector))
		if !main.Verdict(p512, in) {
			die("%s: gnark refuses its own honest proof", n)
		}
		hs = append(hs, honest{n, p512, in})
		fmt.Fprintf(os.Stderr, "honest %s ok\n", n)
	}

	toyProof, toyIn, toyVK := toyCircuit()
	toy, err := NewOracle(toyVK)
	if err != nil {
		die("toy key: %v", err)
	}
	if !toy.Verdict(toyProof, toyIn) {
		die("gnark refuses the toy circuit's own proof")
	}

	if err := os.MkdirAll(*out, 0o755); err != nil {
		die("%v", err)
	}
	os.WriteFile(filepath.Join(*out, "vk.bin"), a.VK, 0o644)
	os.WriteFile(filepath.Join(*out, "vk_toy.bin"), toyVK, 0o644)

	var w strings.Builder
	fmt.Fprintln(&w, provenanceLine(a.VK)) // Story 18.20 criterion 8: the first line names the maker, the prover pin, the key and the commit
	fmt.Fprintf(&w, "# agc-plonk-oracle corpus v1. Every verdict is gnark v0.16.4's Verify. Bit i of a byte string: byte i/8, mask 0x80>>(i%%8).\n")
	fmt.Fprintf(&w, "# honest <name> <proof 512 B hex> <10 inputs hex, comma separated> <4096 verdicts of the proof's bit flips, 1=gnark accepts> <2560 verdicts of the inputs' bit flips>\n")
	fmt.Fprintf(&w, "# case <id> <gnark verdict accept|reject> <asymmetry tag or -> <key main|toy> <proof hex or -> <inputs hex comma separated or ->\n")
	fmt.Fprintf(&w, "vk main vk.bin %s\nvk toy vk_toy.bin %s\n", main.VKSum(), toy.VKSum())
	for _, h := range hs {
		fmt.Fprintf(&w, "honest %s %x %s %s %s\n", h.name, h.proof, join(h.inputs), main.ProofFlips(h.proof, h.inputs), main.InputFlips(h.proof, h.inputs))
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
	addNative := func(id string, o *Oracle, key string, native []byte, in [][]byte, asym string) {
		pub, ok := PublicVector(in)
		verdict := "reject"
		if ok && o.VerdictNative(native, pub) {
			verdict = "accept"
		}
		fmt.Fprintf(&w, "case %s %s %s %s %s %s\n", id, verdict, dash(asym), key, hexOrDash(native), joinOrDash(in))
	}
	// proofs for a different key, and the other direction
	add("toy_proof_on_main_key", main, "main", toyProof, toyIn, "")
	add("toy_proof_on_toy_key", toy, "toy", toyProof, toyIn, "")
	add("main_proof_on_toy_key", toy, "toy", hs[0].proof, hs[0].inputs, "")
	// public inputs swapped between two honest proofs
	for i := 0; i < n; i++ {
		add(fmt.Sprintf("inputs_swapped_%d_%d", i, (i+1)%n), main, "main", hs[i].proof, hs[(i+1)%n].inputs, "")
	}
	// one claimed value, or one point, replaced by another proof's
	scalarOff := []int{256, 288, 320, 352, 384, 416, 480}
	pointOff := []int{0, 32, 64, 96, 128, 160, 192, 224, 448}
	for j, off := range scalarOff {
		p := append([]byte{}, hs[0].proof...)
		copy(p[off:off+32], hs[1].proof[off:off+32])
		add(fmt.Sprintf("claimed_%d_from_another_proof", j), main, "main", p, hs[0].inputs, "")
	}
	for j, off := range pointOff {
		p := append([]byte{}, hs[0].proof...)
		copy(p[off:off+32], hs[1].proof[off:off+32])
		add(fmt.Sprintf("point_%d_from_another_proof", j), main, "main", p, hs[0].inputs, "")
	}
	// lengths
	for _, l := range []int{0, 1, 31, 32, 255, 256, 511} {
		add(fmt.Sprintf("truncated_%d", l), main, "main", hs[0].proof[:l], hs[0].inputs, "")
	}
	add("extended_513_zero_byte", main, "main", append(append([]byte{}, hs[0].proof...), 0), hs[0].inputs, "")
	// gnark's own 520 B serialisation of the honest proof: gnark accepts it, the Rust format is exactly 512 B (a different encoding of one proof)
	addNative("gnark_native_520", main, "main", Frame(hs[0].proof), hs[0].inputs, "length_512_only")
	// a public input given as v + r: gnark's reducing reader sees the same field element and accepts; Rust refuses the alias
	for k := 0; k < NumPublic; k++ {
		in := make([][]byte, NumPublic)
		for i := range in {
			in[i] = append([]byte{}, hs[0].inputs[i]...)
		}
		in[k] = AddModulus(in[k], fr.Modulus())
		if in[k] == nil {
			continue
		}
		pub, _ := ReducedVector(in)
		verdict := "reject"
		if main.VerdictNative(Frame(hs[0].proof), pub) {
			verdict = "accept"
		}
		asym := "-"
		if verdict == "accept" {
			asym = "input_alias_refused"
		}
		fmt.Fprintf(&w, "case input_%d_plus_r %s %s main %x %s\n", k, verdict, asym, hs[0].proof, join(in))
	}
	// per slot: identity, uncompressed flag, sign flag swapped, x + p, and (scalars) v + r
	p := new(big.Int).Set(bn254.ID.BaseField())
	for j, off := range pointOff {
		mod := func(id string, f func(b []byte) []byte) {
			b := f(append([]byte{}, hs[0].proof[off:off+32]...))
			if b == nil {
				return
			}
			q := append([]byte{}, hs[0].proof...)
			copy(q[off:off+32], b)
			add(fmt.Sprintf("point_%d_%s", j, id), main, "main", q, hs[0].inputs, "")
		}
		mod("identity", func(b []byte) []byte { return append([]byte{0x40}, make([]byte, 31)...) })
		mod("flags_00", func(b []byte) []byte { b[0] &= 0x3f; return b })
		mod("sign_flipped", func(b []byte) []byte { b[0] ^= 0x40; return b })
		mod("x_plus_p", func(b []byte) []byte {
			flags := b[0] & 0xc0
			b[0] &= 0x3f
			r := AddModulus(b, p)
			if r == nil || r[0]&0xc0 != 0 {
				return nil
			}
			r[0] |= flags
			return r
		})
	}
	for j, off := range scalarOff {
		b := AddModulus(hs[0].proof[off:off+32], fr.Modulus())
		if b == nil {
			continue
		}
		q := append([]byte{}, hs[0].proof...)
		copy(q[off:off+32], b)
		add(fmt.Sprintf("scalar_%d_plus_r", j), main, "main", q, hs[0].inputs, "")
	}
	if err := os.WriteFile(filepath.Join(*out, "corpus.txt"), []byte(w.String()), 0o644); err != nil {
		die("%v", err)
	}
	fmt.Printf("corpus: %d honest proofs, vk %s, toy vk %s -> %s\n", len(hs), main.VKSum(), toy.VKSum(), *out)
}

func publicBytes(v fr.Vector) [][]byte {
	out := make([][]byte, len(v))
	for i := range v {
		b := v[i].Bytes()
		out[i] = b[:]
	}
	return out
}

func join(in [][]byte) string {
	s := make([]string, len(in))
	for i, b := range in {
		s[i] = fmt.Sprintf("%x", b)
	}
	return strings.Join(s, ",")
}

func joinOrDash(in [][]byte) string {
	if len(in) == 0 {
		return "-"
	}
	return join(in)
}

func hexOrDash(b []byte) string {
	if len(b) == 0 {
		return "-"
	}
	return fmt.Sprintf("%x", b)
}

func dash(s string) string {
	if s == "" {
		return "-"
	}
	return s
}

// Toy is a small circuit with 10 public inputs, unrelated to the payment circuit: the Rust verifier must accept its proof under ITS key (a
// second domain, generator and tau) and refuse it under the payment key.
type Toy struct {
	P [NumPublic]frontend.Variable `gnark:",public"`
	S frontend.Variable
}

func (c *Toy) Define(api frontend.API) error {
	api.AssertIsEqual(api.Mul(c.P[0], c.P[1]), c.P[2])
	api.AssertIsEqual(api.Add(c.P[3], c.P[4]), c.P[5])
	api.AssertIsEqual(api.Mul(c.S, c.S), c.P[6])
	// more constraints, so the domain is 32: the verifier refuses a key whose size is below twice its public inputs, and 10 inputs plus a handful of
	// constraints would otherwise fit 16 (the toy has the same input count as the payment key since Story 24.7a)
	api.AssertIsEqual(api.Add(c.P[0], c.P[1]), c.P[4])
	api.AssertIsEqual(api.Mul(c.P[3], c.P[4]), 56)
	api.AssertIsEqual(api.Mul(c.P[5], c.P[7]), 15)
	api.AssertIsEqual(api.Add(c.P[7], c.P[8]), c.P[9])
	api.AssertIsEqual(api.Mul(c.P[8], c.P[9]), 6)
	api.AssertIsEqual(api.Mul(api.Add(c.P[2], c.P[6]), c.S), 864)
	return nil
}

// toyCircuit returns a 512 B proof, its inputs and the 34,344 B-form key of the toy circuit, on a throwaway tau (NEVER a real setup).
func toyCircuit() ([]byte, [][]byte, []byte) {
	ccs, err := frontend.Compile(ecc.BN254.ScalarField(), scs.NewBuilder, &Toy{})
	if err != nil {
		die("toy compile: %v", err)
	}
	domain, powers := keys.PowersFor(ccs)
	srs, err := kzgbn.NewSRS(uint64(powers), big.NewInt(0x5eed_1234_abcd))
	if err != nil {
		die("%v", err)
	}
	lg, err := kzgbn.ToLagrangeG1(srs.Pk.G1[:domain])
	if err != nil {
		die("%v", err)
	}
	lag := kzgbn.SRS{Vk: srs.Vk}
	lag.Pk.G1 = lg
	pk, vk, err := plonk.Setup(ccs, srs, &lag)
	if err != nil {
		die("toy setup: %v", err)
	}
	asg := &Toy{S: 9}
	vals := []int{3, 5, 15, 7, 8, 15, 81, 1, 2, 3}
	for i, x := range vals {
		asg.P[i] = x
	}
	full, err := frontend.NewWitness(asg, ecc.BN254.ScalarField())
	if err != nil {
		die("%v", err)
	}
	pub, _ := full.Public()
	proof, err := plonk.Prove(ccs, pk, full, backend.WithStatisticalZeroKnowledge())
	if err != nil {
		die("toy prove: %v", err)
	}
	var b bytes.Buffer
	proof.WriteTo(&b)
	p512, err := Unframe(b.Bytes())
	if err != nil {
		die("%v", err)
	}
	var vb bytes.Buffer
	vk.WriteTo(&vb)
	return p512, publicBytes(pub.Vector().(fr.Vector)), vb.Bytes()
}
