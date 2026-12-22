package srs

import (
	"bytes"
	"crypto/sha256"
	"encoding/hex"
	"errors"
	"io"
	"os"
	"path/filepath"
	"testing"
)

// needSetup FAILS (it does not skip) when the Ignition files are absent, naming what is missing and how to get it.
func needSetup(t testing.TB) {
	t.Helper()
	for _, f := range []string{"bn254_g1.dat", "bn254_g2.dat"} {
		if _, err := os.Stat(filepath.Join(CRSDir(), f)); err != nil {
			t.Fatalf("prerequisite missing: %s (set AGC_CRS_DIR, default ~/.bb-crs). Produce it once on a trusted network (bb makes bn254_g1.dat on a first prove; "+
				"bn254_g2.dat is 128 B from crs.aztec.network), then toolchain/check.sh must show its sha256 equal to toolchain/pins.env. See circuits/plonk/README.md, Re-run.", filepath.Join(CRSDir(), f))
		}
	}
}

const payPowers = 65539 // payment.Powers; srs does not import the circuit

func realPins(t *testing.T) Pins {
	t.Helper()
	needSetup(t)
	path, err := FindPins()
	if err != nil {
		t.Fatal(err)
	}
	m, err := ReadPins(path)
	if err != nil {
		t.Fatal(err)
	}
	p, err := SetupPins(m)
	if err != nil {
		t.Fatal(err)
	}
	return p
}

// The real files: pinned, on the curve, in the subgroup, consecutive powers, and the layout written in srs.go holds.
func TestRealSetupIsAccepted(t *testing.T) {
	l, err := Load(CRSDir(), realPins(t), payPowers)
	if err != nil {
		t.Fatalf("the pinned files are refused: %v", err)
	}
	if len(l.G1) != payPowers {
		t.Fatalf("%d powers", len(l.G1))
	}
}

// mini builds a small setup directory: the first n points of the real G1 file and the real G2 file, with its own pins.
func mini(t *testing.T, n int) (g1, g2 []byte) {
	t.Helper()
	needSetup(t)
	f, err := os.Open(filepath.Join(CRSDir(), "bn254_g1.dat"))
	if err != nil {
		t.Fatal(err)
	}
	defer f.Close()
	g1 = make([]byte, n*G1PointBytes)
	if _, err := io.ReadFull(f, g1); err != nil {
		t.Fatal(err)
	}
	g2, err = os.ReadFile(filepath.Join(CRSDir(), "bn254_g2.dat"))
	if err != nil {
		t.Fatal(err)
	}
	return g1, g2
}

func writeDir(t *testing.T, g1, g2 []byte) (string, Pins) {
	t.Helper()
	d := t.TempDir()
	os.WriteFile(filepath.Join(d, "bn254_g1.dat"), g1, 0o644)
	os.WriteFile(filepath.Join(d, "bn254_g2.dat"), g2, 0o644)
	a, b := sha256.Sum256(g1), sha256.Sum256(g2)
	return d, Pins{G1SHA256: hex.EncodeToString(a[:]), G2SHA256: hex.EncodeToString(b[:])}
}

func expect(t *testing.T, name string, err error, want Kind) {
	t.Helper()
	if err == nil {
		t.Errorf("%s: ACCEPTED, want a refusal naming %s", name, want)
		return
	}
	if got := KindOf(err); got != want {
		t.Errorf("%s: refused as %q (%v), want %q", name, got, err, want)
	}
	if !errors.Is(err, &Error{Kind: want}) {
		t.Errorf("%s: errors.Is does not match the kind", name)
	}
}

func clone(b []byte) []byte { return append([]byte{}, b...) }

// A flipped bit in either file is refused BY NAME: the pin catches it first. Then, with the pin recomputed to match the edited file (as if an
// attacker had also edited the pin), every structural check is exercised by a file built to break exactly that check.
func TestFlippedBitsAreRefusedByName(t *testing.T) {
	const n = 600
	g1, g2 := mini(t, n)
	dir, pins := writeDir(t, g1, g2)
	if _, err := Load(dir, pins, n); err != nil {
		t.Fatalf("the unmodified mini setup is refused: %v", err)
	}

	// 1. against the REAL pins' shape: one flipped bit, the pin of the original file
	bad := clone(g1)
	bad[64*300+17] ^= 0x01
	d1, _ := writeDir(t, bad, g2)
	_, err := Load(d1, pins, n)
	expect(t, "one flipped bit in G1", err, G1Hash)
	bad2 := clone(g2)
	bad2[100] ^= 0x80
	d2, _ := writeDir(t, g1, bad2)
	_, err = Load(d2, pins, n)
	expect(t, "one flipped bit in G2", err, G2Hash)

	// 2. with the pin recomputed, each structural check
	structural := func(name string, mutG1 func([]byte), mutG2 func([]byte), want Kind, powers int) {
		a, b := clone(g1), clone(g2)
		if mutG1 != nil {
			mutG1(a)
		}
		if mutG2 != nil {
			mutG2(b)
		}
		d, p := writeDir(t, a, b)
		_, err := Load(d, p, powers)
		expect(t, name, err, want)
	}
	pt := func(i int) int { return i * G1PointBytes }
	structural("a G1 coordinate flipped (off the curve)", func(b []byte) { b[pt(100)+63] ^= 0x01 }, nil, NotOnCurve, n)
	structural("a G1 point at infinity", func(b []byte) { copy(b[pt(100):pt(100)+64], make([]byte, 64)) }, nil, NotOnCurve, n)
	structural("a G1 coordinate not below the modulus", func(b []byte) {
		// x + p fits in 256 bits and satisfies the curve equation modulo p, so only the canonical check can refuse it
		x := b[pt(100) : pt(100)+32]
		addModulus(x)
	}, nil, NotCanonical, n)
	structural("point 0 is not the generator", func(b []byte) { copy(b[0:64], b[64:128]) }, nil, FirstPoint, n)
	structural("a valid point in the wrong place (not consecutive powers)", func(b []byte) { copy(b[pt(300):pt(300)+64], b[pt(301):pt(301)+64]) }, nil, Powers, n)
	structural("two powers exchanged", func(b []byte) {
		t1, t2 := clone(b[pt(10):pt(11)]), clone(b[pt(11):pt(12)])
		copy(b[pt(10):], t2)
		copy(b[pt(11):], t1)
	}, nil, Powers, n)
	structural("the G2 words in the other order (x.c1 || x.c0 ...)", nil, func(b []byte) {
		x0, x1, y0, y1 := clone(b[0:32]), clone(b[32:64]), clone(b[64:96]), clone(b[96:128])
		copy(b[0:], x1)
		copy(b[32:], x0)
		copy(b[64:], y1)
		copy(b[96:], y0)
	}, G2Layout, n)
	structural("a G2 point for another tau", nil, func(b []byte) {
		// the G2 generator itself: on the twist and in G2, but it is not [tau] G2 for this G1 file
		copy(b, g2generator())
	}, Powers, n)
	structural("more powers than the file holds", nil, nil, G1Short, n+1)
}

// A point on the G2 twist but not in the prime-order subgroup (the twist has a large cofactor, so a random twist point is almost never in G2).
func TestG2NotInSubgroupIsRefused(t *testing.T) {
	g1, g2 := mini(t, 100)
	bad := twistPointOutsideG2(t)
	d, p := writeDir(t, g1, bad)
	_, err := Load(d, p, 100)
	expect(t, "a twist point outside G2", err, NotInSubgroup)
	_ = g2
}

// A G2 coordinate >= p (x.c0 + p: the same residue, not canonical).
func TestG2NotCanonicalIsRefused(t *testing.T) {
	g1, g2 := mini(t, 100)
	bad := clone(g2)
	addModulus(bad[0:32])
	d, p := writeDir(t, g1, bad)
	_, err := Load(d, p, 100)
	expect(t, "a G2 coordinate not below the modulus", err, NotCanonical)
}

func TestTooFewPowersAreRefusedNotPanicked(t *testing.T) {
	g1, g2 := mini(t, 100)
	d, p := writeDir(t, g1, g2)
	for _, n := range []int{-1, 0, 1} {
		_, err := Load(d, p, n)
		expect(t, "too few powers", err, Powers)
	}
}

func TestShortG2FileIsRefused(t *testing.T) {
	g1, g2 := mini(t, 100)
	d, p := writeDir(t, g1, g2[:127])
	_, err := Load(d, p, 100)
	expect(t, "a 127-byte G2 file", err, G2Size)
	_, err = Load(filepath.Join(d, "nonexistent"), p, 100)
	expect(t, "a missing directory", err, Unreadable)
}

func TestPinsAreHex(t *testing.T) {
	p := realPins(t)
	if bytes.Equal([]byte(p.G1SHA256), []byte(p.G2SHA256)) {
		t.Fatal("the two pins are equal")
	}
}

// countingOpen replaces the openFile seam for one test: it counts opens by path and, after the G1 file is opened, runs afterG1Open (which may
// replace the file at that path while Load holds the handle).
func countingOpen(t *testing.T, afterG1Open func(path string)) map[string]int {
	t.Helper()
	opens := map[string]int{}
	orig := openFile
	t.Cleanup(func() { openFile = orig })
	openFile = func(path string) (*os.File, error) {
		f, err := orig(path)
		if err == nil {
			opens[filepath.Base(path)]++
			if filepath.Base(path) == "bn254_g1.dat" && afterG1Open != nil {
				afterG1Open(path)
			}
		}
		return f, err
	}
	return opens
}

// Story 16.11 (DW-807): Load opens the G1 file ONCE and the G2 file ONCE, and parses the bytes it hashed. To prove the second half the file at
// the G1 path is REPLACED (a valid-looking but different file: one coordinate flipped, which the structural checks would refuse) the moment Load
// opens it: with a second open, Load would parse the replacement (NotOnCurve); with one read it parses the original, whose hash it just checked.
func TestLoadOpensEachFileOnceAndParsesWhatItHashed(t *testing.T) {
	const n, powers = 600, 500
	g1, g2 := mini(t, n)
	dir, pins := writeDir(t, g1, g2)
	swapped := clone(g1)
	swapped[64*300+63] ^= 0x01
	opens := countingOpen(t, func(path string) {
		tmp := path + ".new"
		if err := os.WriteFile(tmp, swapped, 0o644); err != nil {
			t.Fatal(err)
		}
		if err := os.Rename(tmp, path); err != nil { // the path now names other bytes; the handle Load holds still names the original
			t.Fatal(err)
		}
	})
	l, err := Load(dir, pins, powers)
	if err != nil {
		t.Fatalf("Load parsed something other than the file it hashed: %v", err)
	}
	if opens["bn254_g1.dat"] != 1 || opens["bn254_g2.dat"] != 1 {
		t.Errorf("opens: G1 %d, G2 %d, want 1 and 1", opens["bn254_g1.dat"], opens["bn254_g2.dat"])
	}
	if now, _ := os.ReadFile(filepath.Join(dir, "bn254_g1.dat")); !bytes.Equal(now, swapped) {
		t.Fatal("the test did not replace the file: it proves nothing")
	}
	want, err := parse(g1[:powers*G1PointBytes], g2, powers)
	if err != nil {
		t.Fatal(err)
	}
	for i := range want.G1 {
		if l.G1[i] != want.G1[i] {
			t.Fatalf("point %d is not the point of the hashed file", i)
		}
	}
	if l.TauG2 != want.TauG2 {
		t.Fatal("tau G2 differs")
	}
}

// The digest covers the WHOLE file, not only the parsed prefix: the first `powers` points are valid and untouched, the tail is altered.
func TestLoadRefusesAnAlteredTailAsG1Hash(t *testing.T) {
	const n, powers = 600, 500
	g1, g2 := mini(t, n)
	_, pins := writeDir(t, g1, g2)
	bad := clone(g1)
	bad[len(bad)-1] ^= 0x01
	d, _ := writeDir(t, bad, g2)
	_, err := Load(d, pins, powers)
	expect(t, "an altered tail past the parsed prefix", err, G1Hash)
}

// A file shorter than the circuit needs is refused as G1Short only AFTER its digest matched (the kind order is unchanged); with another digest it
// is G1Hash, the digest of what was read.
func TestLoadShortFileKindOrder(t *testing.T) {
	g1, g2 := mini(t, 100)
	d, pins := writeDir(t, g1, g2)
	_, err := Load(d, pins, 101)
	expect(t, "a short file with its own pin", err, G1Short)
	_, err = Load(d, Pins{G1SHA256: pins.G2SHA256, G2SHA256: pins.G2SHA256}, 101)
	expect(t, "a short file with another pin", err, G1Hash)
}
