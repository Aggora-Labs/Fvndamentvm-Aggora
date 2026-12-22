// The prove harness of the payment circuits (Story 24.7c, D-909 1(c); `payment` and `payment2`, which were written beside the running ones as payment_v2 and payment2_v2 until Story 24.7a folded them in).
// `[CANDIDATE]`: nothing here clears I-9.
//
//	go run ./cmd/agc-prove-v2 -out DIR [-runs N]     (from circuits/plonk; DIR must be OUTSIDE the repository)
//
// For each circuit it compiles, loads its proving and verifying key, and for the trailer flag 0 (case `valid`) and 1 (case
// `handshake_trailer`) proves, verifies with gnark, and writes to DIR: vk_one.bin, vk_two.bin and proofs.txt, which plonk-verifier's
// tests/story_24_7a_real_keys.rs reads (AGC_V2_PROOF_DIR).
//
// THE KEYS (Story 24.7a, T3): by default the REAL ones, made on Aztec's Ignition points by `agc-plonk setup` and installed by
// agc_prover/install.sh into -keys (default $AGC_PLONK_DIR, else ~/.agc-plonk): each agc_payment[2].pk and .vk is read once, hashed and
// compared with its pin in toolchain/pins.env (PLONK_PK_SHA256 and so on), and the vk must equal the committed circuits/plonk/vk file.
// Nothing here makes or changes a key, and nothing it writes is committed (it refuses a DIR inside the repository).
//
// -throwaway (Story 24.7c's mode, kept for the harness's own unit test): a THROWAWAY setup, never a key. It is gnark's test/unsafekzg with
// the fixed toxic seed below, which anyone can read: whoever holds it can forge a proof under these keys. They are not the Ignition
// powers and verify nothing real.
package main

import (
	"bytes"
	"crypto/sha256"
	"encoding/binary"
	"encoding/hex"
	"errors"
	"flag"
	"fmt"
	"io"
	"os"
	"path/filepath"
	"runtime"
	"strings"
	"time"

	"agc.local/plonk/payment"
	"agc.local/plonk/payment2"
	"agc.local/plonk/srs"
	"github.com/consensys/gnark-crypto/ecc"
	"github.com/consensys/gnark-crypto/ecc/bn254/fr"
	"github.com/consensys/gnark/backend"
	"github.com/consensys/gnark/backend/plonk"
	"github.com/consensys/gnark/constraint"
	"github.com/consensys/gnark/frontend"
	"github.com/consensys/gnark/logger"
	"github.com/consensys/gnark/test/unsafekzg"
	"github.com/rs/zerolog"
)

// toxicSeed makes the throwaway setup. It is public on purpose: see the head of this file.
const toxicSeed = "AGC story 24.7c THROWAWAY setup: not a key, verifies nothing real"

// The proof as AGC carries it (512 B) inside gnark's serialisation (520 B): 8 points (256 B), a u32 count of claimed values (6), the
// scalars and the shifted opening (256 B), a u32 count of commitments (0). The same layout as cmd/agc-plonk-oracle/oracle.go.
const (
	proofLen  = 512
	nativeLen = 520
	pointsEnd = 256
)

// toWire drops the two slice counts of gnark's form; it refuses unless they are exactly 6 and 0.
func toWire(native []byte) ([]byte, error) {
	if len(native) != nativeLen {
		return nil, fmt.Errorf("a native proof is %d B, got %d", nativeLen, len(native))
	}
	if binary.BigEndian.Uint32(native[pointsEnd:pointsEnd+4]) != 6 || binary.BigEndian.Uint32(native[nativeLen-4:]) != 0 {
		return nil, errors.New("the slice counts are not (6, 0)")
	}
	return append(append([]byte{}, native[:pointsEnd]...), native[pointsEnd+4:nativeLen-4]...), nil
}

// toNative is the inverse of toWire.
func toNative(wire []byte) ([]byte, error) {
	if len(wire) != proofLen {
		return nil, fmt.Errorf("a proof is %d B, got %d", proofLen, len(wire))
	}
	out := append([]byte{}, wire[:pointsEnd]...)
	out = binary.BigEndian.AppendUint32(out, 6)
	out = append(out, wire[pointsEnd:]...)
	return binary.BigEndian.AppendUint32(out, 0), nil
}

// flagCases: the trailer flag of each proof and the vector case that carries it.
var flagCases = []struct {
	flag int
	name string
}{{0, "valid"}, {1, "handshake_trailer"}}

// circuitOf is one of the two circuits: how to compile it and how to read its two honest witnesses.
type circuitOf struct {
	shape, label, vectors string
	compile               func() (constraint.ConstraintSystem, error)
	witnesses             func(path string) (map[string]frontend.Circuit, error)
}

var circuits = []circuitOf{
	{"one", "one input", "cases.json", payment.Compile, func(path string) (map[string]frontend.Circuit, error) {
		v, err := payment.LoadVectors(path)
		if err != nil {
			return nil, err
		}
		out := map[string]frontend.Circuit{}
		for i := range v.Cases {
			if v.Cases[i].Expect == "accept" {
				out[v.Cases[i].Name] = v.Cases[i].W.Assignment()
			}
		}
		return out, nil
	}},
	{"two", "two inputs", "cases2.json", payment2.Compile, func(path string) (map[string]frontend.Circuit, error) {
		v, err := payment2.LoadVectors(path)
		if err != nil {
			return nil, err
		}
		out := map[string]frontend.Circuit{}
		for i := range v.Cases {
			if v.Cases[i].Expect == "accept" {
				out[v.Cases[i].Name] = v.Cases[i].W.Assignment()
			}
		}
		return out, nil
	}},
}

// proofRecord is one proof: its 512 B form and its public inputs, 32 B big-endian each.
type proofRecord struct {
	shape  string
	flag   int
	name   string
	proof  []byte
	inputs []byte
}

type key struct {
	vk     plonk.VerifyingKey
	bytes  []byte
	domain uint64
}

type made struct {
	real   bool // the proofs are under the real pinned keys, not a throwaway setup
	keys   map[string]key
	proofs []proofRecord
	times  []string // one line per circuit: the prove times of the flag-0 case
}

// keySource says where the proving and verifying keys come from: the real, pinned ones in a directory, or (nil) a throwaway setup.
type keySource struct {
	dir     string            // holds agc_payment.{pk,vk} and agc_payment2.{pk,vk}
	pins    map[string]string // toolchain/pins.env
	vkFiles string            // circuits/plonk/vk: the committed verification keys
}

// files names the key files and the pins of one circuit.
func (c circuitOf) files() (stem, pkPin, vkPin string) {
	if c.shape == "one" {
		return "agc_payment", "PLONK_PK_SHA256", "PLONK_VK_SHA256"
	}
	return "agc_payment2", "PLONK2_PK_SHA256", "PLONK2_VK_SHA256"
}

func sum(b []byte) string { s := sha256.Sum256(b); return hex.EncodeToString(s[:]) }

// load reads the real keys of circuit c, refusing any file that is not the pinned one, a vk that is not the committed file, and a pk made with another vk.
func (ks *keySource) load(c circuitOf) (plonk.ProvingKey, plonk.VerifyingKey, []byte, error) {
	stem, pkPin, vkPin := c.files()
	pkBytes, err := os.ReadFile(filepath.Join(ks.dir, stem+".pk"))
	if err != nil {
		return nil, nil, nil, fmt.Errorf("%s: %w (make it with circuits/plonk/cmd/agc_prover/install.sh)", c.label, err)
	}
	vkBytes, err := os.ReadFile(filepath.Join(ks.dir, stem+".vk"))
	if err != nil {
		return nil, nil, nil, fmt.Errorf("%s: %w", c.label, err)
	}
	if got := sum(pkBytes); got != ks.pins[pkPin] {
		return nil, nil, nil, fmt.Errorf("%s: %s.pk is %s, pinned %s=%s", c.label, stem, got, pkPin, ks.pins[pkPin])
	}
	if got := sum(vkBytes); got != ks.pins[vkPin] {
		return nil, nil, nil, fmt.Errorf("%s: %s.vk is %s, pinned %s=%s", c.label, stem, got, vkPin, ks.pins[vkPin])
	}
	committed, err := os.ReadFile(filepath.Join(ks.vkFiles, stem+".vk"))
	if err != nil || !bytes.Equal(committed, vkBytes) {
		return nil, nil, nil, fmt.Errorf("%s: the installed %s.vk is not the committed circuits/plonk/vk/%s.vk (%v)", c.label, stem, stem, err)
	}
	pk := plonk.NewProvingKey(ecc.BN254)
	if _, err := pk.ReadFrom(bytes.NewReader(pkBytes)); err != nil {
		return nil, nil, nil, fmt.Errorf("%s: pk: %w", c.label, err)
	}
	vk := plonk.NewVerifyingKey(ecc.BN254)
	if _, err := vk.ReadFrom(bytes.NewReader(vkBytes)); err != nil {
		return nil, nil, nil, fmt.Errorf("%s: vk: %w", c.label, err)
	}
	return pk, vk, vkBytes, nil
}

// realKeys finds toolchain/pins.env and circuits/plonk/vk from the working directory (circuits/plonk or below) and names the key directory.
func realKeys(dir string) (*keySource, error) {
	pinsFile, err := srs.FindPins()
	if err != nil {
		return nil, err
	}
	pins, err := srs.ReadPins(pinsFile)
	if err != nil {
		return nil, err
	}
	// pins.env is at <repo>/toolchain/pins.env, the committed keys at <repo>/circuits/plonk/vk
	vkFiles := filepath.Join(filepath.Dir(filepath.Dir(pinsFile)), "circuits", "plonk", "vk")
	if dir == "" {
		dir = os.Getenv("AGC_PLONK_DIR")
	}
	if dir == "" {
		home, err := os.UserHomeDir()
		if err != nil {
			return nil, err
		}
		dir = filepath.Join(home, ".agc-plonk")
	}
	return &keySource{dir: dir, pins: pins, vkFiles: vkFiles}, nil
}

// makeAll compiles, sets up (a throwaway setup when ks is nil, else the real keys in ks) and proves both circuits. Every proof is verified with gnark before it is kept.
func makeAll(testdata string, runs int, log io.Writer, ks *keySource) (*made, error) {
	if runs < 1 {
		return nil, fmt.Errorf("-runs is %d: at least one proof is needed", runs)
	}
	logger.Set(zerolog.Nop())
	out := &made{real: ks != nil, keys: map[string]key{}}
	for _, c := range circuits {
		ccs, err := c.compile()
		if err != nil {
			return nil, fmt.Errorf("%s: compile: %w", c.label, err)
		}
		witnesses, err := c.witnesses(filepath.Join(testdata, c.vectors))
		if err != nil {
			return nil, fmt.Errorf("%s: %w", c.label, err)
		}
		var pk plonk.ProvingKey
		var vk plonk.VerifyingKey
		var vkBytes []byte
		if ks == nil {
			canonical, lagrange, err := unsafekzg.NewSRS(ccs, unsafekzg.WithToxicSeed([]byte(toxicSeed)))
			if err != nil {
				return nil, fmt.Errorf("%s: throwaway setup: %w", c.label, err)
			}
			pk, vk, err = plonk.Setup(ccs, canonical, lagrange)
			if err != nil {
				return nil, fmt.Errorf("%s: setup: %w", c.label, err)
			}
			var b bytes.Buffer
			if _, err := vk.WriteTo(&b); err != nil {
				return nil, fmt.Errorf("%s: key: %w", c.label, err)
			}
			vkBytes = b.Bytes()
		} else if pk, vk, vkBytes, err = ks.load(c); err != nil {
			return nil, err
		}
		domain := ecc.NextPowerOfTwo(uint64(ccs.GetNbConstraints() + ccs.GetNbPublicVariables()))
		out.keys[c.shape] = key{vk, vkBytes, domain}

		for _, f := range flagCases {
			assignment := witnesses[f.name]
			if assignment == nil {
				return nil, fmt.Errorf("%s: no accept case %q in %s", c.label, f.name, c.vectors)
			}
			full, err := frontend.NewWitness(assignment, ecc.BN254.ScalarField())
			if err != nil {
				return nil, fmt.Errorf("%s %s: %w", c.label, f.name, err)
			}
			public, err := full.Public()
			if err != nil {
				return nil, fmt.Errorf("%s %s: %w", c.label, f.name, err)
			}
			n := 1
			if f.flag == 0 {
				n = runs
			}
			var proof plonk.Proof
			var times []string
			for i := 0; i < n; i++ {
				start := time.Now()
				proof, err = plonk.Prove(ccs, pk, full, backend.WithStatisticalZeroKnowledge())
				if err != nil {
					return nil, fmt.Errorf("%s %s: prove: %w", c.label, f.name, err)
				}
				times = append(times, fmt.Sprintf("%.2f", time.Since(start).Seconds()))
				if err := plonk.Verify(proof, vk, public); err != nil {
					return nil, fmt.Errorf("%s %s: gnark refuses its own proof: %w", c.label, f.name, err)
				}
			}
			if f.flag == 0 {
				out.times = append(out.times, fmt.Sprintf("%-12s %s s", c.label, strings.Join(times, "  ")))
			}
			var native bytes.Buffer
			if _, err := proof.WriteTo(&native); err != nil {
				return nil, fmt.Errorf("%s %s: %w", c.label, f.name, err)
			}
			wire, err := toWire(native.Bytes())
			if err != nil {
				return nil, fmt.Errorf("%s %s: %w", c.label, f.name, err)
			}
			var inputs []byte
			for _, e := range public.Vector().(fr.Vector) {
				b := e.Bytes()
				inputs = append(inputs, b[:]...)
			}
			out.proofs = append(out.proofs, proofRecord{c.shape, f.flag, f.name, wire, inputs})
			fmt.Fprintf(log, "%s, flag %d (%s): proved, verified under gnark\n", c.label, f.flag, f.name)
		}
	}
	return out, nil
}

// outputDir resolves what -out names, symbolic links included, and refuses a directory inside a clone of this repository (any ancestor that
// holds circuits/plonk/go.mod). The harness writes only into the path this returns.
func outputDir(out string) (string, error) {
	if out == "" {
		return "", errors.New("-out is required: a directory outside the repository")
	}
	abs, err := filepath.Abs(out)
	if err != nil {
		return "", err
	}
	existing, rest := abs, ""
	for {
		resolved, err := filepath.EvalSymlinks(existing)
		if err == nil {
			existing = resolved
			break
		}
		if !os.IsNotExist(err) || filepath.Dir(existing) == existing {
			return "", err
		}
		if _, err := os.Lstat(existing); err == nil {
			return "", fmt.Errorf("%s is a symbolic link to nothing", existing)
		}
		existing, rest = filepath.Dir(existing), filepath.Join(filepath.Base(existing), rest)
	}
	resolved := filepath.Join(existing, rest)
	for d := resolved; ; d = filepath.Dir(d) {
		if _, err := os.Stat(filepath.Join(d, "circuits", "plonk", "go.mod")); err == nil {
			return "", fmt.Errorf("refusing to write to %s: it is inside the repository %s, and nothing made from a throwaway setup is committed", resolved, d)
		}
		if filepath.Dir(d) == d {
			return resolved, nil
		}
	}
}

// writeAll writes the two keys and the proofs.
func writeAll(dir string, m *made) error {
	if err := os.MkdirAll(dir, 0o755); err != nil {
		return err
	}
	for shape, k := range m.keys {
		if err := os.WriteFile(filepath.Join(dir, "vk_"+shape+".bin"), k.bytes, 0o644); err != nil {
			return err
		}
	}
	var text strings.Builder
	if m.real {
		text.WriteString("# Story 24.7a: proofs under the REAL pinned keys (Ignition points; the pk and vk sha256 are pins in toolchain/pins.env). Test witnesses only. Never commit.\n")
	} else {
		fmt.Fprintf(&text, "# Story 24.7c: proofs on a THROWAWAY setup (toxic seed %q). Not a key; verifies nothing real. Never commit.\n", toxicSeed)
	}
	text.WriteString("# shape flag case proof(512 B, hex) public_inputs(32 B each, hex)\n")
	for _, p := range m.proofs {
		fmt.Fprintf(&text, "%s %d %s %s %s\n", p.shape, p.flag, p.name, hex.EncodeToString(p.proof), hex.EncodeToString(p.inputs))
	}
	return os.WriteFile(filepath.Join(dir, "proofs.txt"), []byte(text.String()), 0o644)
}

func run(out, testdata string, runs int, log io.Writer, throwaway bool, keysDir string) error {
	dir, err := outputDir(out) // before any work: a refused directory costs nothing
	if err != nil {
		return err
	}
	var ks *keySource
	if throwaway {
		fmt.Fprintf(log, "THROWAWAY setup (gnark test/unsafekzg), toxic seed %q: not a key, verifies nothing real\n", toxicSeed)
	} else if ks, err = realKeys(keysDir); err != nil {
		return err
	} else {
		fmt.Fprintf(log, "the REAL keys of %s, held to their pins in toolchain/pins.env and to circuits/plonk/vk\n", ks.dir)
	}
	m, err := makeAll(testdata, runs, log, ks)
	if err != nil {
		return err
	}
	if err := writeAll(dir, m); err != nil {
		return err
	}
	fmt.Fprintf(log, "prove time, gnark's Prove alone, flag 0, %d run(s), %d CPUs:\n", runs, runtime.NumCPU())
	for _, line := range m.times {
		fmt.Fprintln(log, line)
	}
	fmt.Fprintf(log, "wrote vk_one.bin, vk_two.bin and proofs.txt to %s\n", dir)
	return nil
}

func main() {
	out := flag.String("out", "", "directory for the keys and the proofs, outside the repository")
	testdata := flag.String("testdata", "testdata", "the directory of the vector files")
	runs := flag.Int("runs", 3, "how many times the flag-0 proof of each circuit is timed")
	throwaway := flag.Bool("throwaway", false, "use a throwaway setup (a public toxic seed) instead of the real pinned keys")
	keysDir := flag.String("keys", "", "the directory holding agc_payment[2].{pk,vk} (default $AGC_PLONK_DIR, else ~/.agc-plonk)")
	flag.Parse()
	if flag.NArg() != 0 {
		fmt.Fprintln(os.Stderr, "unexpected arguments:", flag.Args())
		os.Exit(2)
	}
	if err := run(*out, *testdata, *runs, os.Stdout, *throwaway, *keysDir); err != nil {
		fmt.Fprintln(os.Stderr, "agc-prove-v2:", err)
		os.Exit(1)
	}
}
