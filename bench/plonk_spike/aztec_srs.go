package main

// Aztec's real BN254 KZG setup (the Ignition ceremony output, as barretenberg's bn254_g1.dat / bn254_g2.dat) loaded into gnark's PLONK.
// Layout, checked by the pairing test below: G1 = 64-byte x||y big-endian per point (point 0 is the generator (1,2));
// G2 file = [tau]G2 as x.c1, x.c0, y.c1, y.c0 (32 bytes each, big-endian). The file's SHA-256 is in toolchain/pins.env.
import (
	"fmt"
	"os"
	"path/filepath"

	"github.com/consensys/gnark-crypto/ecc/bn254"
	"github.com/consensys/gnark-crypto/ecc/bn254/fp"
	kzg_bn254 "github.com/consensys/gnark-crypto/ecc/bn254/kzg"
	"github.com/consensys/gnark/constraint"
	"github.com/consensys/gnark/backend/plonk"
	"github.com/consensys/gnark-crypto/kzg"
)


func crsDir() string {
	if d := os.Getenv("AGC_CRS_DIR"); d != "" {
		return d
	}
	h, _ := os.UserHomeDir()
	return filepath.Join(h, ".bb-crs")
}

func readG1(b []byte) bn254.G1Affine {
	var p bn254.G1Affine
	p.X.SetBytes(b[:32])
	p.Y.SetBytes(b[32:64])
	return p
}

// aztecSRS returns canonical and Lagrange SRS of the sizes gnark's PLONK needs for this constraint system, built from Aztec's points.
func aztecSRS(ccs constraint.ConstraintSystem) (kzg.SRS, kzg.SRS, error) {
	nbConstraints := ccs.GetNbConstraints()
	sizeSystem := nbConstraints + ccs.GetNbPublicVariables()
	n := uint64(1)
	for n < uint64(sizeSystem) {
		n <<= 1
	}
	canon := n + 3
	raw, err := os.Open(filepath.Join(crsDir(), "bn254_g1.dat"))
	if err != nil {
		return nil, nil, err
	}
	defer raw.Close()
	buf := make([]byte, 64*canon)
	if _, err := raw.ReadAt(buf, 0); err != nil {
		return nil, nil, fmt.Errorf("reading %d points: %w", canon, err)
	}
	g2b, err := os.ReadFile(filepath.Join(crsDir(), "bn254_g2.dat"))
	if err != nil || len(g2b) != 128 {
		return nil, nil, fmt.Errorf("g2 file: %v len %d", err, len(g2b))
	}
	var s kzg_bn254.SRS
	s.Pk.G1 = make([]bn254.G1Affine, canon)
	for i := range s.Pk.G1 {
		s.Pk.G1[i] = readG1(buf[64*i:])
		if !s.Pk.G1[i].IsOnCurve() {
			return nil, nil, fmt.Errorf("point %d not on curve (wrong layout)", i)
		}
	}
	_, _, g1, g2 := bn254.Generators()
	if s.Pk.G1[0] != g1 {
		return nil, nil, fmt.Errorf("point 0 is not the generator")
	}
	// The G2 file's coordinate order is not documented: try every order and keep the one the pairing check accepts.
	var tau bn254.G2Affine
	found := false
	var el [4]fp.Element
	for i := range el {
		el[i].SetBytes(g2b[32*i : 32*i+32])
	}
	for _, perm := range [][4]int{{0, 1, 2, 3}, {1, 0, 3, 2}, {0, 1, 3, 2}, {1, 0, 2, 3}, {2, 3, 0, 1}, {3, 2, 1, 0}, {2, 3, 1, 0}, {3, 2, 0, 1}} {
		var c bn254.G2Affine
		c.X.A0, c.X.A1, c.Y.A0, c.Y.A1 = el[perm[0]], el[perm[1]], el[perm[2]], el[perm[3]]
		if !c.IsOnCurve() || !c.IsInSubGroup() {
			continue
		}
		ok, err := bn254.PairingCheck([]bn254.G1Affine{s.Pk.G1[1], negG1(g1)}, []bn254.G2Affine{g2, c})
		if err == nil && ok {
			tau, found = c, true
			fmt.Fprintf(os.Stderr, "G2 file layout (x.a0,x.a1,y.a0,y.a1 taken from words) = %v: on curve, in subgroup, and e([tau]G1,G2) = e(G1,[tau]G2)\n", perm)
			break
		}
	}
	if !found {
		return nil, nil, fmt.Errorf("no coordinate order makes [tau]G2 consistent with the G1 powers")
	}
	s.Vk.G1 = g1
	s.Vk.G2[0] = g2
	s.Vk.G2[1] = tau
	s.Vk.Lines[0] = bn254.PrecomputeLines(s.Vk.G2[0])
	s.Vk.Lines[1] = bn254.PrecomputeLines(s.Vk.G2[1])
	lag := kzg_bn254.SRS{Vk: s.Vk}
	lg, err := kzg_bn254.ToLagrangeG1(s.Pk.G1[:n])
	if err != nil {
		return nil, nil, err
	}
	lag.Pk.G1 = lg
	return &s, &lag, nil
}

func negG1(p bn254.G1Affine) bn254.G1Affine { var q bn254.G1Affine; q.Neg(&p); return q }

var _ = fp.Element{}
var _ = plonk.Setup
