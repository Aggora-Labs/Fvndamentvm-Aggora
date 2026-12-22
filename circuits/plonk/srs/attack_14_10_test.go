package srs

// Story 14.10, Jawad (T1, the setup). Overlay or copy to circuits/plonk/srs/attack_14_10_test.go. EXPECTED GREEN on the tree as read (2026-11-16): each test
// RECORDS a property of the loader that the review brief's item 4 asks about; none of them is a bug in itself (see jawad.md F-14.10-J-4, info).

import (
	"os"
	"path/filepath"
	"testing"

	"github.com/consensys/gnark-crypto/ecc/bn254"
)

func fpBytes(e interface{ Bytes() [32]byte }) []byte { b := e.Bytes(); return b[:] }

// TestAttackAKnownTauSetupPassesTheStructuralChecks: an SRS whose tau is 1 (every power is the generator; [tau]G2 is the G2 generator) is a "valid" setup as far as
// canonical/curve/subgroup/first-point/consecutive-powers go: `parse` accepts it. A setup whose trapdoor is KNOWN forges any proof. So the ONLY thing that keeps such a file out
// is the sha256 pin (`Load`: G2Hash/G1Hash come first). The powers check proves "one tau", never "a secret tau" (it cannot: that is the ceremony's assumption).
func TestAttackAKnownTauSetupPassesTheStructuralChecks(t *testing.T) {
	_, _, g1, g2 := bn254.Generators()
	const n = 8
	g1b := make([]byte, 0, n*G1PointBytes)
	for i := 0; i < n; i++ {
		g1b = append(g1b, fpBytes(&g1.X)...)
		g1b = append(g1b, fpBytes(&g1.Y)...)
	}
	g2b := append(append(append(fpBytes(&g2.X.A0), fpBytes(&g2.X.A1)...), fpBytes(&g2.Y.A0)...), fpBytes(&g2.Y.A1)...)
	if _, err := parse(g1b, g2b, n); err != nil {
		t.Fatalf("the tau=1 setup was refused by the structural checks (%v): then they are stronger than recorded", err)
	}
	// and Load refuses it, by the pin, before any of that (the files on disk, wrong pins)
	dir := t.TempDir()
	if err := os.WriteFile(filepath.Join(dir, "bn254_g1.dat"), g1b, 0o600); err != nil {
		t.Fatal(err)
	}
	if err := os.WriteFile(filepath.Join(dir, "bn254_g2.dat"), g2b, 0o600); err != nil {
		t.Fatal(err)
	}
	_, err := Load(dir, Pins{G1SHA256: "00" + sha256Hex(nil)[2:], G2SHA256: "00" + sha256Hex(nil)[2:]}, n)
	if KindOf(err) != G2Hash {
		t.Fatalf("Load must refuse a foreign setup at the G2 pin, got %v", err)
	}
}

// TestFindPinsIgnoresAForeignPinsFileAboveTheWorkingDirectory (DW-1026; was Jawad's TestAttackFindPinsTakesTheNearestPinsFileAboveTheWorkingDirectory, which
// asserted the old behaviour): a toolchain/pins.env of another tree above the working directory is never returned; a tree holding this module (go.mod
// agc.local/plonk at circuits/plonk) gets ITS toolchain/pins.env; an explicit path is used as given.
func TestFindPinsIgnoresAForeignPinsFileAboveTheWorkingDirectory(t *testing.T) {
	pins := []byte("BN254_CRS_SHA256=" + sha256Hex([]byte("g1")) + "\nBN254_G2_SHA256=" + sha256Hex([]byte("g2")) + "\n")
	mk := func(root string, gomod string, sub ...string) string {
		if err := os.MkdirAll(filepath.Join(root, "toolchain"), 0o755); err != nil {
			t.Fatal(err)
		}
		if err := os.WriteFile(filepath.Join(root, "toolchain", "pins.env"), pins, 0o600); err != nil {
			t.Fatal(err)
		}
		dir := filepath.Join(append([]string{root}, sub...)...)
		if err := os.MkdirAll(dir, 0o755); err != nil {
			t.Fatal(err)
		}
		if gomod != "" {
			if err := os.WriteFile(filepath.Join(dir, "go.mod"), []byte("module "+gomod+"\n\ngo 1.22\n"), 0o600); err != nil {
				t.Fatal(err)
			}
		}
		return dir
	}
	real := func(p string) string { r, _ := filepath.EvalSymlinks(p); return r }
	old, _ := os.Getwd()
	defer os.Chdir(old)

	// 1. a foreign tree (no go.mod of ours, and another module's go.mod): refused
	foreign := t.TempDir()
	work := mk(foreign, "", "work", "dir")
	if err := os.Chdir(work); err != nil {
		t.Fatal(err)
	}
	if got, err := FindPins(); err == nil {
		t.Fatalf("FindPins returned %s from a tree that is not this repository", got)
	}
	other := t.TempDir()
	work = mk(other, "example.com/other", "circuits", "plonk")
	if err := os.Chdir(work); err != nil {
		t.Fatal(err)
	}
	if got, err := FindPins(); err == nil {
		t.Fatalf("FindPins returned %s for another module's tree", got)
	}

	// 2. a tree that holds this module: its own pins file, from any depth
	repo := t.TempDir()
	modDir := mk(repo, moduleName, "circuits", "plonk")
	deep := filepath.Join(modDir, "srs", "x")
	if err := os.MkdirAll(deep, 0o755); err != nil {
		t.Fatal(err)
	}
	if err := os.Chdir(deep); err != nil {
		t.Fatal(err)
	}
	got, err := FindPins()
	if err != nil {
		t.Fatal(err)
	}
	if want := filepath.Join(repo, "toolchain", "pins.env"); real(got) != real(want) {
		t.Fatalf("FindPins returned %s, want this repository's %s", got, want)
	}

	// 3. an explicit path is used as given; a missing one is an error
	explicit := filepath.Join(foreign, "toolchain", "pins.env")
	if got, err := FindPins(explicit); err != nil || got != explicit {
		t.Fatalf("FindPins(explicit) = %s, %v", got, err)
	}
	if _, err := FindPins(filepath.Join(foreign, "nope")); err == nil {
		t.Fatal("a missing explicit path must be an error")
	}
}
