package keys

import (
	"bytes"
	"os"
	"path/filepath"
	"strings"
	"sync"
	"testing"
	"time"

	"github.com/consensys/gnark-crypto/ecc"
	"github.com/consensys/gnark/backend/plonk"
	"github.com/consensys/gnark/frontend"

	"agc.local/plonk/payment2"
	"agc.local/plonk/srs"
)

// Story 14.7: the same gates for the two-input circuit's key as Story 14.4's for the one-input key.

var (
	once2 sync.Once
	art2  *Artifacts
	aerr2 error
)

func built2(t testing.TB) *Artifacts {
	t.Helper()
	once2.Do(func() { art2, aerr2 = BuildFor(Two, srs.CRSDir(), pins(t)) })
	if aerr2 != nil {
		t.Fatalf("setup (two-input): %v", aerr2)
	}
	return art2
}

// The one-input key is the pinned one: its vk and pk are the hashes of toolchain/pins.env (PLONK_VK_SHA256, PLONK_PK_SHA256). Story 24.7a (the cutover) MOVED
// these pins to the pair-key circuit's keys; this test was `TestOneInputKeysAreUnchanged` (Story 14.7's refactor kept the old key).
func TestOneInputKeysArePinned(t *testing.T) {
	a := built(t)
	pinned, err := os.ReadFile(findPins(t))
	if err != nil {
		t.Fatal(err)
	}
	want := func(k string) string {
		for _, l := range strings.Split(string(pinned), "\n") {
			if strings.HasPrefix(l, k+"=") {
				return strings.TrimPrefix(l, k+"=")
			}
		}
		t.Fatalf("%s is not in pins.env", k)
		return ""
	}
	if got := FileSum(a.VK); got != want("PLONK_VK_SHA256") {
		t.Errorf("the one-input vk moved: %s, pinned %s", got, want("PLONK_VK_SHA256"))
	}
	if got := FileSum(a.PK); got != want("PLONK_PK_SHA256") {
		t.Errorf("the one-input pk moved: %s, pinned %s", got, want("PLONK_PK_SHA256"))
	}
}

func findPins(t testing.TB) string {
	t.Helper()
	p, err := srs.FindPins()
	if err != nil {
		t.Fatal(err)
	}
	return p
}

// Two builds in ONE process into clean directories: identical bytes (the CLI two-process run is recorded in results/setup2.txt).
func TestTwoInputSetupIsDeterministic(t *testing.T) {
	a := built2(t)
	d1, d2 := t.TempDir(), t.TempDir()
	if err := a.Write(d1); err != nil {
		t.Fatal(err)
	}
	b, err := BuildFor(Two, srs.CRSDir(), pins(t))
	if err != nil {
		t.Fatal(err)
	}
	if err := b.Write(d2); err != nil {
		t.Fatal(err)
	}
	for _, f := range []string{"agc_payment2.ccs", "agc_payment2.pk", "agc_payment2.vk", "SHA256SUMS"} {
		x, _ := os.ReadFile(filepath.Join(d1, f))
		y, _ := os.ReadFile(filepath.Join(d2, f))
		if len(x) == 0 || !bytes.Equal(x, y) {
			t.Errorf("%s differs between two runs (%d B vs %d B)", f, len(x), len(y))
		}
	}
	if a.Powers != payment2.Powers || a.Domain != 1<<17 || a.Public != payment2.PublicInputs {
		t.Errorf("powers %d domain %d public %d", a.Powers, a.Domain, a.Public)
	}
	t.Logf("constraints %d, public %d, domain %d, powers %d; ccs %d B, pk %d B, vk %d B", a.Constraints, a.Public, a.Domain, a.Powers, len(a.CCS), len(a.PK), len(a.VK))
	t.Logf("sha256 pk %s vk %s", FileSum(a.PK), FileSum(a.VK))
}

// A flipped bit in the pin of G1 or G2 is refused by NAME for the two-input key as well.
func TestTwoInputBuildNamesAFlippedPin(t *testing.T) {
	p := pins(t)
	g1 := p
	g1.G1SHA256 = flip(p.G1SHA256)
	if _, err := BuildFor(Two, srs.CRSDir(), g1); srs.KindOf(err) != srs.G1Hash {
		t.Errorf("a wrong G1 pin: got %v, want a G1Hash refusal", err)
	}
	g2 := p
	g2.G2SHA256 = flip(p.G2SHA256)
	if _, err := BuildFor(Two, srs.CRSDir(), g2); srs.KindOf(err) != srs.G2Hash {
		t.Errorf("a wrong G2 pin: got %v, want a G2Hash refusal", err)
	}
}

// The key builder refuses any power count but the registered one, for either circuit.
func TestBuilderRefusesAnotherPowerCount(t *testing.T) {
	bad := Two
	bad.Powers = 65539 // the one-input budget
	if _, err := BuildFor(bad, srs.CRSDir(), pins(t)); err == nil || !strings.Contains(err.Error(), "powers of tau") {
		t.Errorf("the two-input circuit was built against the one-input power count: %v", err)
	}
	bad = One
	bad.Powers = payment2.Powers
	if _, err := BuildFor(bad, srs.CRSDir(), pins(t)); err == nil || !strings.Contains(err.Error(), "powers of tau") {
		t.Errorf("the one-input circuit was built against the two-input power count: %v", err)
	}
}

// An honest two-input proof verifies; the proof is 520 B as gnark writes it (512 B + two counts) and EACH of the 13 public inputs, changed alone, breaks it.
func TestTwoInputProofVerifiesAndBindsEveryPublicInput(t *testing.T) {
	a := built2(t)
	pk, vk, ccs, err := a.Keys()
	if err != nil {
		t.Fatal(err)
	}
	v, err := payment2.LoadVectors("../testdata/cases2.json")
	if err != nil {
		t.Fatal(err)
	}
	var c *payment2.Case
	for i := range v.Cases {
		if v.Cases[i].Name == "valid" {
			c = &v.Cases[i]
		}
	}
	full, err := frontend.NewWitness(c.W.Assignment(), ecc.BN254.ScalarField())
	if err != nil {
		t.Fatal(err)
	}
	t0 := time.Now()
	proof, err := plonk.Prove(ccs, pk, full)
	if err != nil {
		t.Fatalf("prove: %v", err)
	}
	t.Logf("prove (keys in memory, this machine, default threads): %v", time.Since(t0))
	var pb bytes.Buffer
	if _, err := proof.WriteTo(&pb); err != nil {
		t.Fatal(err)
	}
	if pb.Len() != 520 {
		t.Errorf("proof is %d B as gnark writes it, expected 520", pb.Len())
	}
	pub, _ := full.Public()
	if err := plonk.Verify(proof, vk, pub); err != nil {
		t.Fatalf("an honest proof does not verify: %v", err)
	}
	for i, name := range v.Layout.PublicInputs {
		w := c.W
		bump2(&w, name)
		bad, err := frontend.NewWitness(w.PublicOnly(), ecc.BN254.ScalarField(), frontend.PublicOnly())
		if err != nil {
			t.Fatal(err)
		}
		if plonk.Verify(proof, vk, bad) == nil {
			t.Errorf("public input %d (%s) changed alone and the proof STILL verifies", i+1, name)
		}
	}
}

func bump2(w *payment2.Witness, name string) {
	f := map[string]*string{
		"root": &w.Root, "nf_a": &w.NfA, "nf_b": &w.NfB, "out0": &w.Out0, "out1": &w.Out1, "epoch": &w.Epoch,
		"city_a": &w.CityA, "owed_a": &w.OwedA, "city_b": &w.CityB, "owed_b": &w.OwedB,
		"fee": &w.Fee, "ct0": &w.Ct0, "ct1": &w.Ct1,
	}[name]
	*f = payment2.PlusOne(*f)
}

// Story 14.8a: the node compiles in BOTH keys, so `circuits/plonk/check.sh` rebuilds both and holds each equal to its pin in toolchain/pins.env AND to the
// committed file the node embeds (circuits/plonk/vk/agc_payment.vk, agc_payment2.vk; never hand-made, D-222 item 1). A drift in either is a failure here.
func TestBothCompiledInKeysAreRebuiltToTheirPinsAndTheCommittedFiles(t *testing.T) {
	pinned, err := os.ReadFile(findPins(t))
	if err != nil {
		t.Fatal(err)
	}
	want := func(k string) string {
		for _, l := range strings.Split(string(pinned), "\n") {
			if strings.HasPrefix(l, k+"=") {
				return strings.TrimPrefix(l, k+"=")
			}
		}
		t.Fatalf("%s is not in pins.env", k)
		return ""
	}
	for _, c := range []struct {
		name, pin, file string
		vk              []byte
	}{
		{"one-input", "PLONK_VK_SHA256", "agc_payment.vk", built(t).VK},
		{"two-input", "PLONK2_VK_SHA256", "agc_payment2.vk", built2(t).VK},
	} {
		if got := FileSum(c.vk); got != want(c.pin) {
			t.Errorf("the %s vk rebuilds to %s, pinned %s", c.name, got, want(c.pin))
		}
		committed, err := os.ReadFile(filepath.Join("..", "vk", c.file))
		if err != nil {
			t.Fatalf("the committed %s key: %v", c.name, err)
		}
		if !bytes.Equal(committed, c.vk) {
			t.Errorf("circuits/plonk/vk/%s is not the key the pinned setup rebuilds", c.file)
		}
	}
	if got := FileSum(built2(t).PK); got != want("PLONK2_PK_SHA256") {
		t.Errorf("the two-input pk moved: %s, pinned %s", got, want("PLONK2_PK_SHA256"))
	}
}
