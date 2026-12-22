package srs

import (
	"crypto/sha256"
	"fmt"
	"io/fs"
	"os"
	"path/filepath"
	"regexp"
	"runtime"
	"sort"
	"strings"
	"testing"
)

// The pins in toolchain/pins.env are what this module is built with: the Go toolchain, gnark and gnark-crypto in go.mod AND in the vendored
// copy. (toolchain/check.sh checks the same on a machine without Go tests; this is the same check from inside the suite.)
func TestBuildMatchesPins(t *testing.T) {
	path, err := FindPins()
	if err != nil {
		t.Fatal(err)
	}
	m, err := ReadPins(path)
	if err != nil {
		t.Fatal(err)
	}
	for _, k := range []string{"GO_VERSION", "GO_TARBALL_SHA256", "GNARK_VERSION", "GNARK_CRYPTO_VERSION", "BN254_G2_SHA256", "BN254_CRS_SHA256"} {
		if m[k] == "" {
			t.Fatalf("toolchain/pins.env lacks %s", k)
		}
	}
	if got, want := runtime.Version(), "go"+m["GO_VERSION"]; got != want {
		t.Errorf("built with %s, the pin is %s", got, want)
	}
	root := filepath.Dir(filepath.Dir(path)) // the repo root
	gomod, err := os.ReadFile(filepath.Join(root, "circuits", "plonk", "go.mod"))
	if err != nil {
		t.Fatal(err)
	}
	mods, err := os.ReadFile(filepath.Join(root, "circuits", "plonk", "vendor", "modules.txt"))
	if err != nil {
		t.Fatalf("no vendored dependencies: %v", err)
	}
	for _, c := range []struct{ mod, pin string }{{"github.com/consensys/gnark", "GNARK_VERSION"}, {"github.com/consensys/gnark-crypto", "GNARK_CRYPTO_VERSION"}} {
		want := m[c.pin]
		if !regexp.MustCompile(`(?m)^\s*` + regexp.QuoteMeta(c.mod) + ` ` + regexp.QuoteMeta(want) + `\s*$`).Match(gomod) {
			t.Errorf("go.mod does not require %s %s", c.mod, want)
		}
		if !regexp.MustCompile(`(?m)^# ` + regexp.QuoteMeta(c.mod) + ` ` + regexp.QuoteMeta(want) + `$`).Match(mods) {
			t.Errorf("vendor/modules.txt does not hold %s %s", c.mod, want)
		}
	}
}

// Story 16.11 (DW-807): no environment variable chooses another pins file. A decoy whose digests differ is set through AGC_PINS (the old override)
// and the real file's values are still what FindPins returns.
func TestFindPinsIgnoresTheEnvironment(t *testing.T) {
	want, err := FindPins()
	if err != nil {
		t.Fatal(err)
	}
	real, err := ReadPins(want)
	if err != nil {
		t.Fatal(err)
	}
	decoy := filepath.Join(t.TempDir(), "pins.env")
	if err := os.WriteFile(decoy, []byte("BN254_CRS_SHA256=00\nBN254_G2_SHA256=00\n"), 0o644); err != nil {
		t.Fatal(err)
	}
	t.Setenv("AGC_PINS", decoy)
	got, err := FindPins()
	if err != nil {
		t.Fatal(err)
	}
	if got != want {
		t.Fatalf("FindPins returned %s with AGC_PINS set, want %s", got, want)
	}
	m, err := ReadPins(got)
	if err != nil {
		t.Fatal(err)
	}
	if m["BN254_CRS_SHA256"] != real["BN254_CRS_SHA256"] || m["BN254_CRS_SHA256"] == "00" {
		t.Fatal("the decoy's digests were read")
	}
}

// vendorTreeSum is `(cd circuits/plonk/vendor && find . -type f -print0 | LC_ALL=C sort -z | xargs -0 sha256sum | sha256sum | cut -d' ' -f1)` in Go:
// one "<hex>  ./<path>\n" line per regular file, in byte order of the path (what LC_ALL=C sort gives), then the sha256 of that text.
// Symbolic links and other non-regular entries are an error (find -type f would skip a link and the two would drift), and so is a name sha256sum
// would escape (a backslash or a newline).
func vendorTreeSum(dir string) (string, error) {
	var paths []string
	err := filepath.WalkDir(dir, func(p string, d fs.DirEntry, err error) error {
		if err != nil {
			return err
		}
		if d.IsDir() {
			return nil
		}
		if !d.Type().IsRegular() {
			return fmt.Errorf("%s is not a regular file", p)
		}
		rel, err := filepath.Rel(dir, p)
		if err != nil {
			return err
		}
		rel = "./" + filepath.ToSlash(rel)
		if strings.ContainsAny(rel, "\\\n") {
			return fmt.Errorf("%q: a name sha256sum escapes", rel)
		}
		paths = append(paths, rel)
		return nil
	})
	if err != nil {
		return "", err
	}
	sort.Strings(paths) // byte order
	var text strings.Builder
	for _, rel := range paths {
		b, err := os.ReadFile(filepath.Join(dir, rel))
		if err != nil {
			return "", err
		}
		fmt.Fprintf(&text, "%x  %s\n", sha256.Sum256(b), rel)
	}
	return fmt.Sprintf("%x", sha256.Sum256([]byte(text.String()))), nil
}

// The vendored tree is a named tree: its digest equals PLONK_VENDOR_TREE_SHA256 (toolchain/check.sh computes the same with sha256sum).
func TestVendorTreeMatchesPin(t *testing.T) {
	path, err := FindPins()
	if err != nil {
		t.Fatal(err)
	}
	m, err := ReadPins(path)
	if err != nil {
		t.Fatal(err)
	}
	want := m["PLONK_VENDOR_TREE_SHA256"]
	if len(want) != 64 {
		t.Fatalf("toolchain/pins.env lacks PLONK_VENDOR_TREE_SHA256")
	}
	got, err := vendorTreeSum(filepath.Join(filepath.Dir(filepath.Dir(path)), "circuits", "plonk", "vendor"))
	if err != nil {
		t.Fatal(err)
	}
	if got != want {
		t.Errorf("the vendored tree digests to %s, the pin PLONK_VENDOR_TREE_SHA256 is %s", got, want)
	}
}
