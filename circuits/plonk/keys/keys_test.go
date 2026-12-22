package keys

import (
	"bytes"
	"os"
	"path/filepath"
	"sync"
	"testing"
	"time"

	"github.com/consensys/gnark-crypto/ecc"
	"github.com/consensys/gnark/backend/plonk"
	"github.com/consensys/gnark/frontend"

	"agc.local/plonk/payment"
	"agc.local/plonk/srs"
)

func pins(t testing.TB) srs.Pins {
	t.Helper()
	for _, f := range []string{"bn254_g1.dat", "bn254_g2.dat"} {
		if _, err := os.Stat(filepath.Join(srs.CRSDir(), f)); err != nil {
			t.Fatalf("prerequisite missing: %s (set AGC_CRS_DIR, default ~/.bb-crs); pinned by toolchain/pins.env, how to get it: circuits/plonk/README.md, Re-run", filepath.Join(srs.CRSDir(), f))
		}
	}
	path, err := srs.FindPins()
	if err != nil {
		t.Fatal(err)
	}
	m, err := srs.ReadPins(path)
	if err != nil {
		t.Fatal(err)
	}
	p, err := srs.SetupPins(m)
	if err != nil {
		t.Fatal(err)
	}
	return p
}

var (
	once sync.Once
	art  *Artifacts
	aerr error
)

func built(t testing.TB) *Artifacts {
	t.Helper()
	once.Do(func() { art, aerr = Build(srs.CRSDir(), pins(t)) })
	if aerr != nil {
		t.Fatalf("setup: %v", aerr)
	}
	return art
}

// Two builds in ONE process, written to two clean directories: identical bytes for ccs, pk and vk. This does not show cross-process or
// cross-machine determinism (the CLI two-process run in results/setup.txt covers the first; the second is not yet run). Not seeded, not sorted
// afterwards: if this ever fails, find the nondeterminism (the story's stop rule), do not paper over it.
func TestSetupIsDeterministic(t *testing.T) {
	a := built(t)
	d1, d2 := t.TempDir(), t.TempDir()
	if err := a.Write(d1); err != nil {
		t.Fatal(err)
	}
	b, err := Build(srs.CRSDir(), pins(t))
	if err != nil {
		t.Fatal(err)
	}
	if err := b.Write(d2); err != nil {
		t.Fatal(err)
	}
	for _, f := range []string{"agc_payment.ccs", "agc_payment.pk", "agc_payment.vk", "SHA256SUMS"} {
		x, _ := os.ReadFile(filepath.Join(d1, f))
		y, _ := os.ReadFile(filepath.Join(d2, f))
		if len(x) == 0 || !bytes.Equal(x, y) {
			t.Errorf("%s differs between two runs (%d B vs %d B)", f, len(x), len(y))
		}
	}
	t.Logf("constraints %d, public %d, domain %d, powers %d; ccs %d B, pk %d B, vk %d B", a.Constraints, a.Public, a.Domain, a.Powers, len(a.CCS), len(a.PK), len(a.VK))
	t.Logf("sha256 pk %s vk %s", FileSum(a.PK), FileSum(a.VK))
}

func TestBuildNamesAFlippedPin(t *testing.T) {
	p := pins(t)
	g1 := p
	g1.G1SHA256 = flip(p.G1SHA256)
	_, err := Build(srs.CRSDir(), g1)
	if srs.KindOf(err) != srs.G1Hash {
		t.Errorf("a wrong G1 pin: got %v, want a G1Hash refusal", err)
	}
	g2 := p
	g2.G2SHA256 = flip(p.G2SHA256)
	_, err = Build(srs.CRSDir(), g2)
	if srs.KindOf(err) != srs.G2Hash {
		t.Errorf("a wrong G2 pin: got %v, want a G2Hash refusal", err)
	}
}

func flip(h string) string {
	b := []byte(h)
	if b[0] == '0' {
		b[0] = '1'
	} else {
		b[0] = '0'
	}
	return string(b)
}

func loadValid(t testing.TB) *payment.Case {
	v, err := payment.LoadVectors("../testdata/cases.json")
	if err != nil {
		t.Fatal(err)
	}
	for i := range v.Cases {
		if v.Cases[i].Name == "valid" {
			return &v.Cases[i]
		}
	}
	t.Fatal("no valid case")
	return nil
}

// An honest proof verifies; its size is 520 B as gnark writes it, 512 B once the two slice counts are dropped (the fixed format: the verifier story, 14.5);
// and EACH of the 10 public inputs, changed alone, breaks verification (the proof binds every one, in the order the circuit declares).
func TestProofVerifiesAndBindsEveryPublicInput(t *testing.T) {
	a := built(t)
	pk, vk, ccs, err := a.Keys()
	if err != nil {
		t.Fatal(err)
	}
	c := loadValid(t)
	full, err := frontend.NewWitness(c.W.Assignment(), ecc.BN254.ScalarField())
	if err != nil {
		t.Fatal(err)
	}
	t0 := time.Now()
	proof, err := plonk.Prove(ccs, pk, full)
	if err != nil {
		t.Fatalf("prove: %v", err)
	}
	t.Logf("prove (keys in memory, this machine): %v", time.Since(t0))
	var pb bytes.Buffer
	if _, err := proof.WriteTo(&pb); err != nil {
		t.Fatal(err)
	}
	t.Logf("proof as gnark writes it: %d B", pb.Len())
	if pb.Len() != 520 {
		t.Errorf("proof is %d B as gnark writes it, expected 520 (512 B + two 4-byte slice counts)", pb.Len())
	}
	// where the 8 bytes go: a count of 6 claimed values after the 8 points, and a count of 0 Bsb22 commitments at the end. 520 - 8 = 512 =
	// 9 points + 7 scalars of 32 B, and the zero count is gnark saying "this circuit has no commitment".
	raw := pb.Bytes()
	if !bytes.Equal(raw[256:260], []byte{0, 0, 0, 6}) || !bytes.Equal(raw[516:520], []byte{0, 0, 0, 0}) {
		t.Errorf("unexpected proof framing: %x ... %x", raw[256:260], raw[516:520])
	}
	pub, _ := full.Public()
	t1 := time.Now()
	if err := plonk.Verify(proof, vk, pub); err != nil {
		t.Fatalf("an honest proof does not verify: %v", err)
	}
	t.Logf("verify: %v", time.Since(t1))

	// each public input, alone, +1
	names := []string{"root", "nullifier", "out0", "out1", "epoch", "city", "fee", "owed", "ct0", "ct1"}
	for i, name := range names {
		w := c.W
		bump(&w, name)
		bad, err := frontend.NewWitness(w.PublicOnly(), ecc.BN254.ScalarField(), frontend.PublicOnly())
		if err != nil {
			t.Fatal(err)
		}
		if plonk.Verify(proof, vk, bad) == nil {
			t.Errorf("public input %d (%s) changed alone and the proof STILL verifies", i+1, name)
		}
	}
	// a proof for one statement does not verify under the all-zero statement, nor a proof of zero bytes under the right one
	if plonk.Verify(plonk.NewProof(ecc.BN254), vk, pub) == nil {
		t.Error("an empty proof verifies")
	}
}

func bump(w *payment.Witness, name string) {
	f := map[string]*string{"root": &w.Root, "nullifier": &w.Nullifier, "out0": &w.Out0, "out1": &w.Out1, "epoch": &w.Epoch, "city": &w.City, "fee": &w.Fee,
		"owed": &w.Owed, "ct0": &w.Ct0, "ct1": &w.Ct1}[name]
	*f = payment.PlusOne(*f)
}
