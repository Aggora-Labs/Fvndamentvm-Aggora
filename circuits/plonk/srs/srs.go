// Package srs loads Aztec's Ignition setup (the points barretenberg ships as bn254_g1.dat and bn254_g2.dat) into gnark's KZG, and REFUSES
// anything that is not exactly the pinned file. It is the loader the proving and verification keys of AGC's PLONK circuit are made from, so
// whatever it accepts is trusted by every node: it checks, in this order, and names the check that failed (an Error with a Kind):
//
//	G2Hash       the 128-byte G2 file's sha256 equals the pin (toolchain/pins.env BN254_G2_SHA256)
//	G1Hash       the whole G1 file's sha256 equals the pin (BN254_CRS_SHA256); each file is READ ONCE and the digest is of the bytes parsed (Story 16.11)
//	G1Short      the G1 file holds at least the number of powers the circuit needs
//	NotCanonical a coordinate is not below the field modulus (gnark-crypto's SetBytes would silently reduce it)
//	NotOnCurve   a G1 point is not on y^2 = x^3 + 3 (or is the point at infinity)
//	NotInSubgroup a point is not in the prime-order subgroup
//	FirstPoint   point 0 is not the generator (tau^0 * G1)
//	G2Layout     the G2 point is not on the twist / not in G2 / not [tau]G2 under the layout below
//	Powers       the points are not consecutive powers of ONE tau: a random linear combination fails e(sum r_i [tau^(i+1)], G2) = e(sum r_i [tau^i], [tau]G2)
//
// FILE LAYOUT (found once against a pairing check on 2026-11-06, now fixed and WRITTEN DOWN here; the loader no longer tries orders):
//
//	bn254_g1.dat   N consecutive points of 64 bytes: x (32 bytes, big-endian) || y (32 bytes, big-endian), affine, NOT in Montgomery form,
//	               NOT compressed. Point i is [tau^i] G1, so point 0 is the generator (1, 2). N is far above what a circuit needs (the file is
//	               256 MiB = 4,194,304 points; the payment circuit uses its first 65,539).
//	bn254_g2.dat   exactly 128 bytes: [tau] G2 as the four 32-byte big-endian words  x.c0 || x.c1 || y.c0 || y.c1,  where the extension-field
//	               element is c0 + c1 * u (gnark-crypto's fptower.E2 {A0: c0, A1: c1}); i.e. the real parts first, as gnark-crypto's own order
//	               X.A0, X.A1, Y.A0, Y.A1. Found by trying all 24 orderings of the four words against e([tau]G1, G2) = e(G1, [tau]G2): exactly one passes. Only [tau] G2 is stored; G2 itself is the standard generator.
//
// `[CANDIDATE]`: nothing here is audited and nothing clears I-9. The setup is a universal one (the Ignition ceremony); the assumption that at
// least one of its participants was honest is Aztec's, and is named in docs/design.md section 3.3.
package srs

import (
	"crypto/rand"
	"crypto/sha256"
	"encoding/hex"
	"errors"
	"fmt"
	"io"
	"os"
	"path/filepath"

	"github.com/consensys/gnark-crypto/ecc"
	"github.com/consensys/gnark-crypto/ecc/bn254"
	"github.com/consensys/gnark-crypto/ecc/bn254/fp"
	"github.com/consensys/gnark-crypto/ecc/bn254/fr"
)

const (
	// G1PointBytes is the size of one point of bn254_g1.dat.
	G1PointBytes = 64
	// G2FileBytes is the size of bn254_g2.dat.
	G2FileBytes = 128
)

// Kind names the check that failed.
type Kind string

const (
	G1Hash        Kind = "G1Hash"
	G2Hash        Kind = "G2Hash"
	G1Short       Kind = "G1Short"
	G2Size        Kind = "G2Size"
	NotCanonical  Kind = "NotCanonical"
	NotOnCurve    Kind = "NotOnCurve"
	NotInSubgroup Kind = "NotInSubgroup"
	FirstPoint    Kind = "FirstPoint"
	G2Layout      Kind = "G2Layout"
	Powers        Kind = "Powers"
	Unreadable    Kind = "Unreadable"
)

// Error is a refusal, naming the check.
type Error struct {
	Kind   Kind
	Detail string
}

func (e *Error) Error() string { return fmt.Sprintf("setup refused: %s: %s", e.Kind, e.Detail) }

// Is lets errors.Is(err, &Error{Kind: k}) match on the kind alone.
func (e *Error) Is(target error) bool {
	t, ok := target.(*Error)
	return ok && t.Kind == e.Kind
}

// KindOf returns the kind of a refusal, or "" if err is not one.
func KindOf(err error) Kind {
	var e *Error
	if errors.As(err, &e) {
		return e.Kind
	}
	return ""
}

func refuse(k Kind, f string, a ...any) error { return &Error{Kind: k, Detail: fmt.Sprintf(f, a...)} }

// Pins are the sha256 digests (lowercase hex) of the two files, from toolchain/pins.env.
type Pins struct {
	G1SHA256 string
	G2SHA256 string
}

// Loaded is a checked setup: the first N powers of tau in G1 and [tau] G2.
type Loaded struct {
	G1    []bn254.G1Affine
	TauG2 bn254.G2Affine
}

// openFile is the one door through which Load opens a setup file (a seam so a test can count the opens and swap the path under a held handle).
var openFile = os.Open

// Load checks the two files in dir against the pins and returns the first `powers` points of G1 and [tau]G2. Each file is opened and read ONCE:
// the G1 digest is taken over the very bytes that are then parsed (the prefix `powers` points long, read through the hasher, then the rest of the
// file drained into the same hasher), so a file replaced after the check cannot be parsed in place of the file that was hashed (DW-807).
func Load(dir string, pins Pins, powers int) (*Loaded, error) {
	if powers < 2 {
		return nil, refuse(Powers, "%d powers requested: at least 2 are needed to check consecutive powers", powers)
	}
	g1Path, g2Path := filepath.Join(dir, "bn254_g1.dat"), filepath.Join(dir, "bn254_g2.dat")

	g2b, err := readAll(g2Path)
	if err != nil {
		return nil, refuse(Unreadable, "%v (the Ignition files are a prerequisite: see circuits/plonk/README.md, Re-run)", err)
	}
	if len(g2b) != G2FileBytes {
		return nil, refuse(G2Size, "%s is %d bytes, want %d", g2Path, len(g2b), G2FileBytes)
	}
	if got := sha256Hex(g2b); got != pins.G2SHA256 {
		return nil, refuse(G2Hash, "%s has sha256 %s, the pin is %s", g2Path, got, pins.G2SHA256)
	}

	f, err := openFile(g1Path)
	if err != nil {
		return nil, refuse(Unreadable, "%v", err)
	}
	defer f.Close()
	st, err := f.Stat()
	if err != nil {
		return nil, refuse(Unreadable, "%v", err)
	}
	need := int64(powers) * G1PointBytes
	prefix := make([]byte, min(need, st.Size())) // never more than the file holds, so a short file costs no big allocation
	h := sha256.New()
	n, err := io.ReadFull(io.TeeReader(f, h), prefix)
	if err != nil && err != io.EOF && err != io.ErrUnexpectedEOF {
		return nil, refuse(Unreadable, "%v", err)
	}
	prefix = prefix[:n]
	rest, err := io.Copy(h, f)
	if err != nil {
		return nil, refuse(Unreadable, "%v", err)
	}
	if got := hex.EncodeToString(h.Sum(nil)); got != pins.G1SHA256 {
		return nil, refuse(G1Hash, "%s has sha256 %s, the pin is %s", g1Path, got, pins.G1SHA256)
	}
	if int64(len(prefix)) < need {
		return nil, refuse(G1Short, "%s holds %d points, the circuit needs %d", g1Path, (int64(len(prefix))+rest)/G1PointBytes, powers)
	}
	return parse(prefix, g2b, powers)
}

// readAll reads a whole file through the openFile seam.
func readAll(path string) ([]byte, error) {
	f, err := openFile(path)
	if err != nil {
		return nil, err
	}
	defer f.Close()
	// The G2 file is 128 bytes: read at most 1 MiB, so a wrong or special file at that path costs no memory (what is read is hashed next, so a longer file is still refused).
	return io.ReadAll(io.LimitReader(f, 1<<20))
}

// parse is Load's structural half, on bytes already read and hash-checked (it is also what the tests drive, with files whose pin they set).
func parse(g1b, g2b []byte, powers int) (*Loaded, error) {
	if powers < 2 {
		return nil, refuse(Powers, "%d powers requested: at least 2 are needed to check consecutive powers", powers)
	}
	if len(g1b) < powers*G1PointBytes || len(g2b) != G2FileBytes {
		return nil, refuse(Powers, "buffers too short: %d G1 bytes for %d powers, %d G2 bytes", len(g1b), powers, len(g2b))
	}
	pts := make([]bn254.G1Affine, powers)
	for i := range pts {
		p, err := readG1(g1b[i*G1PointBytes:(i+1)*G1PointBytes], i)
		if err != nil {
			return nil, err
		}
		pts[i] = p
	}
	_, _, g1, g2 := bn254.Generators()
	if pts[0] != g1 {
		return nil, refuse(FirstPoint, "point 0 is not the generator (1, 2)")
	}
	tau, err := readG2(g2b)
	if err != nil {
		return nil, err
	}
	if err := consecutivePowers(pts, tau, g2); err != nil {
		return nil, err
	}
	return &Loaded{G1: pts, TauG2: tau}, nil
}

func sha256Hex(b []byte) string {
	s := sha256.Sum256(b)
	return hex.EncodeToString(s[:])
}

func canonical(e *fp.Element, b []byte) bool { return e.SetBytesCanonical(b) == nil }

func readG1(b []byte, i int) (bn254.G1Affine, error) {
	var p bn254.G1Affine
	if !canonical(&p.X, b[:32]) || !canonical(&p.Y, b[32:64]) {
		return p, refuse(NotCanonical, "G1 point %d has a coordinate not below the field modulus", i)
	}
	if p.IsInfinity() || !p.IsOnCurve() {
		return p, refuse(NotOnCurve, "G1 point %d is not on the curve (or is the point at infinity)", i)
	}
	if !p.IsInSubGroup() {
		return p, refuse(NotInSubgroup, "G1 point %d is not in the prime-order subgroup", i)
	}
	return p, nil
}

// readG2 reads [tau] G2 in the layout written above: x.c0 || x.c1 || y.c0 || y.c1.
func readG2(b []byte) (bn254.G2Affine, error) {
	var q bn254.G2Affine
	if !canonical(&q.X.A0, b[0:32]) || !canonical(&q.X.A1, b[32:64]) || !canonical(&q.Y.A0, b[64:96]) || !canonical(&q.Y.A1, b[96:128]) {
		return q, refuse(NotCanonical, "the G2 point has a coordinate not below the field modulus")
	}
	if q.IsInfinity() || !q.IsOnCurve() {
		return q, refuse(G2Layout, "the G2 point is not on the twist (or is infinity): the layout x.c0 || x.c1 || y.c0 || y.c1 does not hold")
	}
	if !q.IsInSubGroup() {
		return q, refuse(NotInSubgroup, "the G2 point is not in G2")
	}
	return q, nil
}

// consecutivePowers checks that pts[i] = [tau^i] G1 for ONE tau, the one whose G2 image is tauG2: with random r_i,
// e(sum r_i pts[i+1], G2) == e(sum r_i pts[i], tauG2). A single wrong point makes this fail except with probability 1/r (about 2^-254).
func consecutivePowers(pts []bn254.G1Affine, tauG2, g2 bn254.G2Affine) error {
	n := len(pts) - 1
	rs := make([]fr.Element, n)
	for i := range rs {
		var b [32]byte
		if _, err := rand.Read(b[:]); err != nil {
			return refuse(Unreadable, "no randomness: %v", err)
		}
		rs[i].SetBytes(b[:])
	}
	var lo, hi bn254.G1Affine
	if _, err := lo.MultiExp(pts[:n], rs, ecc.MultiExpConfig{}); err != nil {
		return refuse(Powers, "%v", err)
	}
	if _, err := hi.MultiExp(pts[1:], rs, ecc.MultiExpConfig{}); err != nil {
		return refuse(Powers, "%v", err)
	}
	var negLo bn254.G1Affine
	negLo.Neg(&lo)
	ok, err := bn254.PairingCheck([]bn254.G1Affine{hi, negLo}, []bn254.G2Affine{g2, tauG2})
	if err != nil || !ok {
		return refuse(Powers, "the %d points are not consecutive powers of the tau whose G2 image is in bn254_g2.dat", len(pts))
	}
	return nil
}
