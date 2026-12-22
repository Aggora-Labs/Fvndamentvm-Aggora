// Package keys turns the pinned Ignition setup and the compiled payment circuit into the proving key and the verification key, and does
// nothing else: no randomness, no clock, no map iteration, no environment on the path from the inputs to the bytes. Two runs on a clean
// directory give byte-identical keys (TestSetupIsDeterministic), which is what lets anyone rebuild the genesis keys and compare a sha256.
//
// `[CANDIDATE]`: nothing here is audited and nothing clears I-9.
package keys

import (
	"bytes"
	"crypto/sha256"
	"encoding/hex"
	"fmt"
	"os"
	"path/filepath"

	"github.com/consensys/gnark-crypto/ecc"
	"github.com/consensys/gnark-crypto/ecc/bn254"
	kzgbn "github.com/consensys/gnark-crypto/ecc/bn254/kzg"
	"github.com/consensys/gnark/backend/plonk"
	"github.com/consensys/gnark/constraint"

	"agc.local/plonk/payment"
	"agc.local/plonk/payment2"
	"agc.local/plonk/srs"
)

// Circuit names one payment circuit this module can make keys for: the one-input circuit (Story 14.4; the pair-key circuit since Story 24.7a) or the two-input circuit (Story 14.7; likewise). The set is
// CLOSED: a key is made for one of these two and for nothing else, each with its registered power count and its own file names.
type Circuit struct {
	Name    string
	Compile func() (constraint.ConstraintSystem, error)
	Powers  int
	// File is the stem of the key files: File + ".ccs", ".pk", ".vk".
	File string
}

var (
	// One is the 10-public-input, one-note circuit: its keys are the pinned PLONK_PK_SHA256 / PLONK_VK_SHA256.
	One = Circuit{Name: "payment", Compile: payment.Compile, Powers: payment.Powers, File: "agc_payment"}
	// Two is the 13-public-input, two-note circuit, on its own key.
	Two = Circuit{Name: "payment2", Compile: payment2.Compile, Powers: payment2.Powers, File: "agc_payment2"}
)

// ByName returns the circuit named "one" or "two" (the command-line and prover selector), or false.
func ByName(n string) (Circuit, bool) {
	switch n {
	case "one":
		return One, true
	case "two":
		return Two, true
	}
	return Circuit{}, false
}

// Artifacts are the serialised outputs of one setup run.
type Artifacts struct {
	CCS, PK, VK []byte
	// File is the stem of the key files (agc_payment for the one-input circuit).
	File string
	// Constraints, Public, Domain are the size of the compiled circuit; Powers is the number of G1 powers it consumed.
	Constraints, Public, Domain, Powers int
}

// FileSum is the sha256 of b in lowercase hex.
func FileSum(b []byte) string {
	s := sha256.Sum256(b)
	return hex.EncodeToString(s[:])
}

// PowersFor is the number of G1 powers of tau gnark's PLONK needs for a system of this size: the domain (the next power of two of
// constraints + public inputs) plus 3.
func PowersFor(ccs constraint.ConstraintSystem) (domain, powers int) {
	size := ccs.GetNbConstraints() + ccs.GetNbPublicVariables()
	domain = 1
	for domain < size {
		domain <<= 1
	}
	return domain, domain + 3
}

// Build makes the one-input circuit's keys (Story 14.4).
func Build(crsDir string, pins srs.Pins) (*Artifacts, error) { return BuildFor(One, crsDir, pins) }

// BuildFor compiles circuit c (refusing one with a commitment), loads and checks the setup in crsDir against pins, and makes the keys. It REFUSES a circuit
// that needs any number of powers of tau other than c.Powers.
func BuildFor(c Circuit, crsDir string, pins srs.Pins) (*Artifacts, error) {
	ccs, err := c.Compile()
	if err != nil {
		return nil, err
	}
	domain, powers := PowersFor(ccs)
	if powers != c.Powers {
		return nil, fmt.Errorf("the %s circuit needs %d powers of tau (domain %d), but %d are registered: growing or shrinking the circuit is a decision, not a quiet change", c.Name, powers, domain, c.Powers)
	}
	loaded, err := srs.Load(crsDir, pins, powers)
	if err != nil {
		return nil, err
	}
	canon, lagrange, err := kzgSRS(loaded, domain)
	if err != nil {
		return nil, err
	}
	pk, vk, err := plonk.Setup(ccs, canon, lagrange)
	if err != nil {
		return nil, err
	}
	a := &Artifacts{File: c.File, Constraints: ccs.GetNbConstraints(), Public: ccs.GetNbPublicVariables(), Domain: domain, Powers: powers}
	var b bytes.Buffer
	if _, err := ccs.WriteTo(&b); err != nil {
		return nil, err
	}
	a.CCS = append([]byte{}, b.Bytes()...)
	b.Reset()
	if _, err := pk.WriteTo(&b); err != nil {
		return nil, err
	}
	a.PK = append([]byte{}, b.Bytes()...)
	b.Reset()
	if _, err := vk.WriteTo(&b); err != nil {
		return nil, err
	}
	a.VK = append([]byte{}, b.Bytes()...)
	return a, nil
}

// kzgSRS builds gnark's canonical and Lagrange-form SRS from the checked points.
func kzgSRS(l *srs.Loaded, domain int) (*kzgbn.SRS, *kzgbn.SRS, error) {
	var s kzgbn.SRS
	s.Pk.G1 = l.G1
	_, _, g1, g2 := bn254.Generators()
	s.Vk.G1 = g1
	s.Vk.G2[0] = g2
	s.Vk.G2[1] = l.TauG2
	s.Vk.Lines[0] = bn254.PrecomputeLines(s.Vk.G2[0])
	s.Vk.Lines[1] = bn254.PrecomputeLines(s.Vk.G2[1])
	lag := kzgbn.SRS{Vk: s.Vk}
	lg, err := kzgbn.ToLagrangeG1(s.Pk.G1[:domain])
	if err != nil {
		return nil, nil, err
	}
	lag.Pk.G1 = lg
	return &s, &lag, nil
}

// Write puts ccs, pk and vk in dir with a SHA256SUMS file (sha256sum -c format).
func (a *Artifacts) Write(dir string) error {
	if err := os.MkdirAll(dir, 0o755); err != nil {
		return err
	}
	stem := a.File
	if stem == "" {
		stem = "agc_payment"
	}
	var sums bytes.Buffer
	for _, f := range []struct {
		name string
		data []byte
	}{{stem + ".ccs", a.CCS}, {stem + ".pk", a.PK}, {stem + ".vk", a.VK}} {
		if err := os.WriteFile(filepath.Join(dir, f.name), f.data, 0o644); err != nil {
			return err
		}
		fmt.Fprintf(&sums, "%s  %s\n", FileSum(f.data), f.name)
	}
	return os.WriteFile(filepath.Join(dir, "SHA256SUMS"), sums.Bytes(), 0o644)
}

// Keys parses the serialised keys and constraint system.
func (a *Artifacts) Keys() (plonk.ProvingKey, plonk.VerifyingKey, constraint.ConstraintSystem, error) {
	pk := plonk.NewProvingKey(ecc.BN254)
	vk := plonk.NewVerifyingKey(ecc.BN254)
	ccs := plonk.NewCS(ecc.BN254)
	if _, err := pk.ReadFrom(bytes.NewReader(a.PK)); err != nil {
		return nil, nil, nil, err
	}
	if _, err := vk.ReadFrom(bytes.NewReader(a.VK)); err != nil {
		return nil, nil, nil, err
	}
	if _, err := ccs.ReadFrom(bytes.NewReader(a.CCS)); err != nil {
		return nil, nil, nil, err
	}
	return pk, vk, ccs, nil
}
