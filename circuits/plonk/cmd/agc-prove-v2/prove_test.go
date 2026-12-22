package main

import (
	"bytes"
	"fmt"
	"io"
	"os"
	"path/filepath"
	"testing"

	"github.com/consensys/gnark-crypto/ecc"
	"github.com/consensys/gnark-crypto/ecc/bn254/fr"
	"github.com/consensys/gnark/backend/plonk"
	"github.com/consensys/gnark/backend/witness"
)

// verdictUnder is gnark's answer for a 512 B proof and its public inputs under one key. Anything that does not parse is a refusal.
func verdictUnder(t *testing.T, vk plonk.VerifyingKey, wire, inputs []byte) bool {
	t.Helper()
	native, err := toNative(wire)
	if err != nil {
		t.Fatal(err)
	}
	proof := plonk.NewProof(ecc.BN254)
	if _, err := proof.ReadFrom(bytes.NewReader(native)); err != nil {
		return false
	}
	public, err := witness.New(ecc.BN254.ScalarField())
	if err != nil {
		t.Fatal(err)
	}
	n := len(inputs) / 32
	values := make(chan any, n)
	for i := 0; i < n; i++ {
		var e fr.Element
		if err := e.SetBytesCanonical(inputs[32*i : 32*i+32]); err != nil {
			return false
		}
		values <- e
	}
	close(values)
	if err := public.Fill(n, 0, values); err != nil {
		t.Fatal(err)
	}
	return plonk.Verify(proof, vk, public) == nil
}

// TestStory247cRealProofsVerifyUnderGnark (D-909 1(c), DW-1893's throwaway half): a real proof of each new circuit, with the trailer flag
// 0 and 1, verifies; a flipped public input or proof byte does not.
func TestStory247cRealProofsVerifyUnderGnark(t *testing.T) {
	m, err := makeAll("../../testdata", 1, io.Discard, nil)
	if err != nil {
		t.Fatal(err)
	}
	wantPublic := map[string]int{"one": 10, "two": 13}
	wantDomain := map[string]uint64{"one": 1 << 16, "two": 1 << 17}
	for shape, n := range wantPublic {
		k, ok := m.keys[shape]
		if !ok {
			t.Fatalf("no key for %q", shape)
		}
		if got := k.vk.NbPublicWitness(); got != n {
			t.Errorf("%s: the key has %d public inputs, want %d", shape, got, n)
		}
		if k.domain != wantDomain[shape] {
			t.Errorf("%s: domain %d, want %d", shape, k.domain, wantDomain[shape])
		}
		// the domain is also what the key's own bytes say (version 0, 1, then the size)
		if got := beU64(k.bytes[16:24]); got != wantDomain[shape] {
			t.Errorf("%s: the written key's size is %d, want %d", shape, got, wantDomain[shape])
		}
	}
	seen := map[string]bool{}
	for _, p := range m.proofs {
		id := p.shape + "/" + p.name
		seen[id] = true
		vk := m.keys[p.shape].vk
		if len(p.proof) != 512 || len(p.inputs) != 32*wantPublic[p.shape] {
			t.Fatalf("%s: %d B of proof, %d B of inputs", id, len(p.proof), len(p.inputs))
		}
		if !verdictUnder(t, vk, p.proof, p.inputs) {
			t.Fatalf("%s: refused (control)", id)
		}
		inputs := bytes.Clone(p.inputs)
		inputs[31] ^= 1
		if verdictUnder(t, vk, p.proof, inputs) {
			t.Errorf("%s: accepted with a flipped public input", id)
		}
		proof := bytes.Clone(p.proof)
		proof[len(proof)-1] ^= 1
		if verdictUnder(t, vk, proof, p.inputs) {
			t.Errorf("%s: accepted with a flipped proof byte", id)
		}
		native, err := toNative(p.proof)
		if err != nil {
			t.Fatal(err)
		}
		if back, err := toWire(native); err != nil || !bytes.Equal(back, p.proof) {
			t.Errorf("%s: the framing does not round-trip: %v", id, err)
		}
		parsed := plonk.NewProof(ecc.BN254)
		if _, err := parsed.ReadFrom(bytes.NewReader(native)); err != nil {
			t.Fatal(err)
		}
		var again bytes.Buffer
		if _, err := parsed.WriteTo(&again); err != nil || !bytes.Equal(again.Bytes(), native) {
			t.Errorf("%s: gnark does not write back the framed bytes: %v", id, err)
		}
	}
	for _, id := range []string{"one/valid", "one/handshake_trailer", "two/valid", "two/handshake_trailer"} {
		if !seen[id] {
			t.Errorf("no proof for %s", id)
		}
	}
	if len(m.proofs) != 4 {
		t.Errorf("%d proofs, want 4", len(m.proofs))
	}

	dir := t.TempDir()
	if err := writeAll(dir, m); err != nil {
		t.Fatal(err)
	}
	for _, f := range []string{"vk_one.bin", "vk_two.bin", "proofs.txt"} {
		if i, err := os.Stat(filepath.Join(dir, f)); err != nil || i.Size() == 0 {
			t.Errorf("%s was not written: %v", f, err)
		}
	}
}

func beU64(b []byte) (v uint64) {
	for _, x := range b {
		v = v<<8 | uint64(x)
	}
	return v
}

// TestStory247cTheHarnessRefusesAnOutputInsideTheRepository: also through a symbolic link, and before any work; a directory outside is
// accepted (the control).
func TestStory247cTheHarnessRefusesAnOutputInsideTheRepository(t *testing.T) {
	here, err := os.Getwd() // circuits/plonk/cmd/agc-prove-v2
	if err != nil {
		t.Fatal(err)
	}
	root := filepath.Clean(filepath.Join(here, "..", "..", "..", ".."))
	outside := t.TempDir()
	link := filepath.Join(outside, "into-the-repository")
	if err := os.Symlink(filepath.Join(root, "circuits"), link); err != nil {
		t.Fatal(err)
	}
	dangling := filepath.Join(outside, "to-nothing")
	if err := os.Symlink(filepath.Join(root, "no-such-directory"), dangling); err != nil {
		t.Fatal(err)
	}
	for _, out := range []string{"", ".", "proofs", root, filepath.Join(root, "circuits", "plonk", "vk"), filepath.Join(root, "new", "deeper"),
		link, filepath.Join(link, "new"), dangling} {
		var log bytes.Buffer
		if err := run(out, "../../testdata", 1, &log, true, ""); err == nil {
			t.Errorf("-out %q was accepted", out)
		}
		if log.Len() != 0 {
			t.Errorf("-out %q: work started before the refusal", out)
		}
	}
	for _, out := range []string{outside, filepath.Join(outside, "new", "deeper")} {
		if _, err := outputDir(out); err != nil {
			t.Errorf("-out %q outside the repository is refused: %v", out, err)
		}
	}
	if _, err := os.Stat(filepath.Join(root, "new")); err == nil {
		t.Error("a refused directory was created")
	}
}

// TestStory247aRealProofsVerifyUnderTheRealKeys (D-909 section 2 item 2, DW-1893): under the REAL pinned keys (Ignition points, installed by
// agc_prover/install.sh and held to toolchain/pins.env and to circuits/plonk/vk), a real proof of each circuit with the trailer flag 0 and 1
// verifies under gnark; EACH public input (10 and 13), changed alone, is refused; a proof of one circuit is refused under the other's key. The
// Rust verifier's half is plonk-verifier/tests/story_24_7a_real_keys.rs, on the proofs this harness writes.
func TestStory247aRealProofsVerifyUnderTheRealKeys(t *testing.T) {
	ks, err := realKeys("")
	if err != nil {
		t.Fatal(err)
	}
	m, err := makeAll("../../testdata", 1, io.Discard, ks)
	if err != nil {
		t.Fatal(err)
	}
	if !m.real {
		t.Fatal("the proofs are not marked as made under the real keys")
	}
	wantPublic := map[string]int{"one": 10, "two": 13}
	seen := map[string]bool{}
	for _, p := range m.proofs {
		id := fmt.Sprintf("%s/flag %d", p.shape, p.flag)
		seen[id] = true
		vk := m.keys[p.shape].vk
		if len(p.proof) != 512 || len(p.inputs) != 32*wantPublic[p.shape] {
			t.Fatalf("%s: %d B of proof, %d B of inputs", id, len(p.proof), len(p.inputs))
		}
		if !verdictUnder(t, vk, p.proof, p.inputs) {
			t.Fatalf("%s: refused under the real key (control)", id)
		}
		for i := 0; i < wantPublic[p.shape]; i++ {
			inputs := bytes.Clone(p.inputs)
			inputs[32*i+31] ^= 1
			if verdictUnder(t, vk, p.proof, inputs) {
				t.Errorf("%s: public input %d changed alone and the proof STILL verifies", id, i+1)
			}
		}
		other := "two"
		if p.shape == "two" {
			other = "one"
		}
		// the other circuit's key, with the inputs padded with zeros or cut to its count: a key refusal, not only a count refusal
		pad := bytes.Clone(p.inputs)
		for len(pad) < 32*wantPublic[other] {
			pad = append(pad, make([]byte, 32)...)
		}
		if verdictUnder(t, m.keys[other].vk, p.proof, pad[:32*wantPublic[other]]) {
			t.Errorf("%s: a proof of the %s-input circuit verifies under the %s-input key", id, p.shape, other)
		}
	}
	for _, id := range []string{"one/flag 0", "one/flag 1", "two/flag 0", "two/flag 1"} {
		if !seen[id] {
			t.Errorf("no proof for %s", id)
		}
	}
	// the loader refuses a key that is not the pinned one
	bad := *ks
	bad.pins = map[string]string{}
	for k, v := range ks.pins {
		bad.pins[k] = v
	}
	bad.pins["PLONK_PK_SHA256"] = "00" + bad.pins["PLONK_PK_SHA256"][2:]
	if _, _, _, err := bad.load(circuits[0]); err == nil {
		t.Error("a proving key that is not the pinned one was loaded")
	}
}
