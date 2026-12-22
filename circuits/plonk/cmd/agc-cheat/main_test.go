package main

// Story 18.20 criterion 4 (D-831), the Go half: the forced proofs the CHEATING prover made (circuits/plonk/results/cheating-prover.sh, AGC_CHEAT_DIR)
// are each REFUSED by gnark's own, UNPATCHED Verify under the committed, pinned verification keys, and the control (the honest `valid` case proved by
// the same patched prover) is ACCEPTED, so each refusal is the constraint's and not the patch's. The Rust verifier's half, refusal by name, is
// plonk-verifier/tests/story_18_20_cheating.rs. These tests run in the REAL build (no agc_cheat tag): this package holds no cheating prover here.

import (
	"bufio"
	"bytes"
	"encoding/hex"
	"os"
	"path/filepath"
	"sort"
	"strings"
	"testing"

	"agc.local/plonk/srs"
	"github.com/consensys/gnark-crypto/ecc"
	"github.com/consensys/gnark-crypto/ecc/bn254/fr"
	bnplonk "github.com/consensys/gnark/backend/plonk/bn254"
	"github.com/consensys/gnark/frontend"
)

const scriptHint = "make the forced proofs with circuits/plonk/results/cheating-prover.sh (it prints the directory) and set AGC_CHEAT_DIR to it"

// forcedLine is one line of forced-<circuit>.tsv.
type forcedLine struct {
	proof  []byte
	inputs [][]byte
}

func readForced(t *testing.T, path string, public int) map[string]forcedLine {
	t.Helper()
	f, err := os.Open(path)
	if err != nil {
		t.Fatalf("%v: %s", err, scriptHint)
	}
	defer f.Close()
	out := map[string]forcedLine{}
	sc := bufio.NewScanner(f)
	sc.Buffer(make([]byte, 1<<20), 1<<20)
	for n := 1; sc.Scan(); n++ {
		fields := strings.Split(sc.Text(), "\t")
		if len(fields) != 3 || fields[0] == "" || len(fields[1]) != 2*proofLen {
			t.Fatalf("%s:%d: not `name<TAB>1,024 hex<TAB>words`", path, n)
		}
		proof, err := hex.DecodeString(fields[1])
		if err != nil {
			t.Fatalf("%s:%d: %v", path, n, err)
		}
		ws := strings.Split(fields[2], ",")
		if len(ws) != public {
			t.Fatalf("%s:%d: %d public inputs, the circuit has %d", path, n, len(ws), public)
		}
		var inputs [][]byte
		for _, w := range ws {
			b, err := hex.DecodeString(w)
			if err != nil || len(b) != 32 {
				t.Fatalf("%s:%d: a public input is not 32 bytes of hex", path, n)
			}
			inputs = append(inputs, b)
		}
		if _, dup := out[fields[0]]; dup {
			t.Fatalf("%s: case %s twice", path, fields[0])
		}
		out[fields[0]] = forcedLine{proof, inputs}
	}
	if err := sc.Err(); err != nil {
		t.Fatal(err)
	}
	return out
}

// gnarkAccepts is gnark's verdict: the 512 B form reframed to its 520 B serialisation, read whole, the inputs read canonically, then Verify.
func gnarkAccepts(t *testing.T, vk *bnplonk.VerifyingKey, l forcedLine) bool {
	t.Helper()
	native, err := toNative(l.proof)
	if err != nil {
		t.Fatal(err)
	}
	var p bnplonk.Proof
	r := bytes.NewReader(native)
	if _, err := p.ReadFrom(r); err != nil || r.Len() != 0 {
		return false
	}
	pub := make(fr.Vector, len(l.inputs))
	for i, b := range l.inputs {
		if pub[i].SetBytesCanonical(b) != nil {
			return false
		}
	}
	return bnplonk.Verify(&p, vk, pub) == nil
}

func TestStory1820CheatingProversProofsAreRefusedUnderThePinnedKeys(t *testing.T) {
	dir := os.Getenv("AGC_CHEAT_DIR")
	if dir == "" {
		t.Fatalf("AGC_CHEAT_DIR is not set: %s", scriptHint)
	}
	rows, err := readExpect("../../testdata/cheat_expect.json")
	if err != nil {
		t.Fatal(err)
	}
	pinsFile, err := srs.FindPins()
	if err != nil {
		t.Fatal(err)
	}
	pins, err := srs.ReadPins(pinsFile)
	if err != nil {
		t.Fatal(err)
	}
	counted := map[string]int{}
	for _, name := range []string{"one", "two"} {
		sh := shapes[name]
		vkBytes, err := os.ReadFile(filepath.Join("..", "..", "vk", sh.stem+".vk"))
		if err != nil {
			t.Fatal(err)
		}
		if got := fileSum(vkBytes); got != pins[sh.vkPin] {
			t.Fatalf("%s: circuits/plonk/vk/%s.vk is %s, pinned %s=%s", name, sh.stem, got, sh.vkPin, pins[sh.vkPin])
		}
		var vk bnplonk.VerifyingKey
		if _, err := vk.ReadFrom(bytes.NewReader(vkBytes)); err != nil {
			t.Fatal(err)
		}
		forced := readForced(t, filepath.Join(dir, "forced-"+name+".tsv"), sh.public)
		cases, err := sh.cases(filepath.Join("..", "..", "testdata", sh.vectors))
		if err != nil {
			t.Fatal(err)
		}
		// the row set of the file is the table's, exactly
		var want, have []string
		for _, r := range rows {
			if r.Circuit == name {
				want = append(want, r.Case)
			}
		}
		for c := range forced {
			have = append(have, c)
		}
		sort.Strings(want)
		sort.Strings(have)
		if strings.Join(want, " ") != strings.Join(have, " ") {
			t.Fatalf("%s: forced-%s.tsv holds cases\n  %v\nthe table testdata/cheat_expect.json names\n  %v", name, name, have, want)
		}
		for _, r := range rows {
			if r.Circuit != name {
				continue
			}
			id := name + " " + r.Tag + "/" + r.Input + " (" + r.Case + ")"
			l := forced[r.Case]
			// the proof is of THIS case's statement: its public inputs are the case's
			c, ok := cases[r.Case]
			if !ok || c.expect != r.Expect {
				t.Fatalf("%s: not a %q case of %s", id, r.Expect, sh.vectors)
			}
			full, err := frontend.NewWitness(c.assignment, ecc.BN254.ScalarField())
			if err != nil {
				t.Fatal(err)
			}
			public, err := full.Public()
			if err != nil {
				t.Fatal(err)
			}
			if words(public.Vector().(fr.Vector)) != func() string {
				s := make([]string, len(l.inputs))
				for i := range l.inputs {
					s[i] = hex.EncodeToString(l.inputs[i])
				}
				return strings.Join(s, ",")
			}() {
				t.Errorf("%s: the proof's public inputs are not the case's", id)
				continue
			}
			got := gnarkAccepts(t, &vk, l)
			switch {
			case r.Tag == "control" && !got:
				t.Errorf("%s: the CONTROL is refused by gnark: the patched prover's honest proof does not verify, so no refusal here means anything", id)
			case r.Tag != "control" && got:
				t.Errorf("%s: FINDING (R6): a proof of a FALSE witness verifies under the pinned key", id)
			}
			counted[name]++
		}
	}
	t.Logf("gnark (unpatched) under the pinned keys: %d one-input and %d two-input proofs, every forced one refused, each control accepted", counted["one"], counted["two"])
	if counted["one"] != 16 || counted["two"] != 27 {
		t.Fatalf("checked %d and %d rows; the table has 16 and 27 (15 classes and 26 classes and inputs, plus a control each)", counted["one"], counted["two"])
	}
}

// TestStory1820TheRealBuildHoldsNoCheatingProver: the untagged build (this one) refuses to start, before it reads an argument or a file, so the real
// build of the module never contains a cheating prover.
func TestStory1820TheRealBuildHoldsNoCheatingProver(t *testing.T) {
	if cheatBuild {
		t.Fatal("this test runs in the real build: the agc_cheat tag is set")
	}
	for _, args := range [][]string{nil, {"-circuit", "one", "-out", t.TempDir()}, {"-circuit", "two", "-out", t.TempDir(), "-case", "value_created"}} {
		var stdout, stderr bytes.Buffer
		code := run(args, &stdout, &stderr)
		if code != exitRefused || stdout.Len() != 0 || strings.TrimSpace(stderr.String()) != refusalText {
			t.Errorf("%v: exit %d, stdout %q, stderr %q; want exit %d, nothing on stdout and the refusal", args, code, stdout.String(), stderr.String(), exitRefused)
		}
	}
}

// The table is what the story fixes: one row per why: class (per input in the two-input circuit), each a refuse case of the vector files, and the controls.
func TestStory1820TheCheatTableIsTheStorys(t *testing.T) {
	rows, err := readExpect("../../testdata/cheat_expect.json")
	if err != nil {
		t.Fatal(err)
	}
	var one, two []string
	for _, r := range rows {
		id := r.Tag
		if r.Input != "" {
			id += "_" + r.Input
		}
		if r.Circuit == "one" {
			one = append(one, id)
		} else {
			two = append(two, id)
		}
	}
	wantOne := "control range city tree nullifier age k_lookup k_root k_age owed k_bound conservation out0 out1 digest0 digest1"
	wantTwo := "control range city_a city_b tree_a tree_b nullifier_a nullifier_b age_a age_b k_lookup_a k_lookup_b k_root_a k_root_b k_age_a k_age_b " +
		"owed_a owed_b k_bound_a k_bound_b distinct_nullifier distinct_index conservation out0 out1 digest0 digest1"
	if strings.Join(one, " ") != wantOne || strings.Join(two, " ") != wantTwo {
		t.Fatalf("the table's classes are\n  %v\n  %v", one, two)
	}
}
