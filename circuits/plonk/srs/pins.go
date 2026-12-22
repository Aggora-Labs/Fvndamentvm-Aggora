package srs

import (
	"bufio"
	"encoding/hex"
	"fmt"
	"os"
	"path/filepath"
	"strings"
)

// ReadPins parses toolchain/pins.env (KEY=VALUE lines, # comments). It is the one place the Go side learns the pinned values; they are not
// repeated in Go source.
func ReadPins(path string) (map[string]string, error) {
	f, err := os.Open(path)
	if err != nil {
		return nil, err
	}
	defer f.Close()
	m := map[string]string{}
	sc := bufio.NewScanner(f)
	for sc.Scan() {
		l := strings.TrimSpace(sc.Text())
		if l == "" || strings.HasPrefix(l, "#") {
			continue
		}
		k, v, ok := strings.Cut(l, "=")
		if !ok {
			continue
		}
		m[strings.TrimSpace(k)] = strings.TrimSpace(v)
	}
	return m, sc.Err()
}

// SetupPins picks the two file digests out of the pins.
func SetupPins(m map[string]string) (Pins, error) {
	p := Pins{G1SHA256: m["BN254_CRS_SHA256"], G2SHA256: m["BN254_G2_SHA256"]}
	for _, h := range []string{p.G1SHA256, p.G2SHA256} {
		if b, err := hex.DecodeString(h); err != nil || len(b) != 32 || h != strings.ToLower(h) {
			return p, fmt.Errorf("toolchain/pins.env: BN254_CRS_SHA256 and BN254_G2_SHA256 must be 64 lowercase hex digits")
		}
	}
	return p, nil
}

// moduleName is the module path of circuits/plonk (its go.mod); FindPins only trusts a go.mod that declares it.
const moduleName = "agc.local/plonk"

// FindPins returns the path of THIS repository's toolchain/pins.env. With no argument it walks up from the working directory to the go.mod that
// declares agc.local/plonk (circuits/plonk) and takes <repository root>/toolchain/pins.env, the root being two levels above that module; a
// toolchain/pins.env of any other tree above the working directory is never read (Story 16.11, DW-807; DW-1026: it used to return the nearest one).
// With one non-empty argument that path is used as given (it must exist). There is no environment variable and no flag that names another file
// besides that argument: what the tools pin against is the file in the tree.
func FindPins(explicit ...string) (string, error) {
	if len(explicit) > 1 {
		return "", fmt.Errorf("FindPins takes at most one explicit path")
	}
	if len(explicit) == 1 && explicit[0] != "" {
		if _, err := os.Stat(explicit[0]); err != nil {
			return "", err
		}
		return explicit[0], nil
	}
	d, err := os.Getwd()
	if err != nil {
		return "", err
	}
	for {
		if isPlonkModule(filepath.Join(d, "go.mod")) {
			c := filepath.Join(d, "..", "..", "toolchain", "pins.env")
			if _, err := os.Stat(c); err != nil {
				return "", fmt.Errorf("toolchain/pins.env not found at the repository root above %s", d)
			}
			return filepath.Clean(c), nil
		}
		if p := filepath.Dir(d); p != d {
			d = p
			continue
		}
		return "", fmt.Errorf("the %s module (circuits/plonk) was not found above the working directory: run from inside this repository or pass the pins file", moduleName)
	}
}

func isPlonkModule(gomod string) bool {
	f, err := os.Open(gomod)
	if err != nil {
		return false
	}
	defer f.Close()
	sc := bufio.NewScanner(f)
	for sc.Scan() {
		if f := strings.Fields(sc.Text()); len(f) == 2 && f[0] == "module" {
			return f[1] == moduleName
		}
	}
	return false
}

// CRSDir is where the setup files live: $AGC_CRS_DIR, else ~/.bb-crs (the directory the node and the wallet already use for bb).
func CRSDir() string {
	if d := os.Getenv("AGC_CRS_DIR"); d != "" {
		return d
	}
	h, _ := os.UserHomeDir()
	return filepath.Join(h, ".bb-crs")
}
