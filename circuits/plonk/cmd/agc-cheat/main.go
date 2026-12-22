// agc-cheat: the CHEATING prover's harness (Story 18.20 criterion 4, D-831). A TEST-ONLY program. `[CANDIDATE]`: nothing here clears I-9.
//
//	agc-cheat -circuit one|two -out DIR [-case NAME[,NAME...]] [-expect FILE] [-testdata DIR] [-keys DIR] [-pins FILE] [-vkdir DIR]
//
// It proves FALSE witnesses (vector cases whose expect is "refuse") with gnark's prover, and the honest case `valid` first as the control, under the
// REAL pinned proving keys, and writes DIR/forced-<circuit>.tsv: one line per case,
//
//	name <TAB> proof (the 512 B form, 1,024 hex characters) <TAB> public inputs (32-byte big-endian words, hex, joined by commas)
//
// and DIR/cheat-<circuit>.log (per case: the constraints the solver found unsatisfied, the quotient coefficients dropped, gnark's verdict in process).
// With no -case it proves every row of -expect (testdata/cheat_expect.json) for the circuit.
//
// THE PROVER CHEATS ONLY IN A PATCHED BUILD. gnark's real prover refuses a false witness (its solver stops at the first unsatisfied constraint). This
// program is useful only when built with the build tag `agc_cheat` against a SCRATCH copy of the module whose vendored gnark carries
// circuits/plonk/results/cheating-prover.patch (the solver records and goes on; the quotient's remainder is dropped). Only
// circuits/plonk/results/cheating-prover.sh builds it so. The untagged build (the one `go vet ./...` and `go build ./...` make in the repository) REFUSES
// TO START, so the real build of this module never contains a cheating prover; and the tagged build does not compile against the real vendored tree
// (cheat_on.go names the patch's exported record).
//
// Every forced proof must be refused by the Rust verifier (by name, plonk-verifier/tests/story_18_20_cheating.rs) and by gnark's unpatched Verify
// (TestStory1820CheatingProversProofsAreRefusedUnderThePinnedKeys; `agc-plonk-oracle verify`); the control must verify under both, so a refusal is the
// constraint's and not the patch's. Nothing it writes is committed (it refuses a DIR inside the repository).
package main

import (
	"bytes"
	"crypto/sha256"
	"encoding/binary"
	"encoding/hex"
	"encoding/json"
	"errors"
	"flag"
	"fmt"
	"io"
	"os"
	"path/filepath"
	"strings"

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
	"github.com/rs/zerolog"
)

// Exit statuses.
const (
	exitOK      = 0
	exitFailed  = 1 // a key, a file, a case or the control is wrong
	exitUsage   = 2
	exitRefused = 3 // the untagged build: no cheating prover here
	exitFinding = 5 // every file was written, and a FORCED proof verified in process: a finding (R6), never a pass
)

// refusalText is what the untagged build says, and all it does.
const refusalText = "agc-cheat: refused: this build holds no cheating prover (it was built without the agc_cheat tag, as every real build is). " +
	"The cheating prover exists only in a scratch copy of gnark patched by circuits/plonk/results/cheating-prover.patch, built and run by circuits/plonk/results/cheating-prover.sh"

const usageText = "usage: agc-cheat -circuit one|two -out DIR [-case NAME[,NAME...]] [-expect FILE] [-testdata DIR] [-keys DIR] [-pins FILE] [-vkdir DIR]"

// controlCase is the honest witness proved first through the same prover: it must verify.
const controlCase = "valid"

// The proof as AGC carries it (512 B) inside gnark's serialisation (520 B): 8 points (256 B), a u32 count of claimed values (6), the scalars and
// the shifted opening (256 B), a u32 count of commitments (0). The layout of cmd/agc_prover's unframe and cmd/agc-plonk-oracle's Frame.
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

// ---- the expectation table (testdata/cheat_expect.json) -----------------------------------------------------------------------------------

// expectRow is one row of testdata/cheat_expect.json.
type expectRow struct {
	Circuit string  `json:"circuit"`
	Tag     string  `json:"tag"`
	Input   string  `json:"input"`
	Case    string  `json:"case"`
	Expect  string  `json:"expect"`
	Rust    *string `json:"rust"`
}

// readExpect reads the table and refuses a malformed one: an unknown circuit, an expect other than accept/refuse, a control that is not `valid`, a
// case named twice for one circuit.
func readExpect(path string) ([]expectRow, error) {
	b, err := os.ReadFile(path)
	if err != nil {
		return nil, err
	}
	dec := json.NewDecoder(bytes.NewReader(b))
	dec.DisallowUnknownFields()
	var f struct {
		Story string      `json:"story"`
		Note  string      `json:"note"`
		Rows  []expectRow `json:"rows"`
	}
	if err := dec.Decode(&f); err != nil {
		return nil, fmt.Errorf("%s: %w", path, err)
	}
	seen := map[string]bool{}
	for _, r := range f.Rows {
		key := r.Circuit + "/" + r.Case
		switch {
		case r.Circuit != "one" && r.Circuit != "two":
			return nil, fmt.Errorf("%s: row %s: circuit %q", path, key, r.Circuit)
		case r.Expect != "accept" && r.Expect != "refuse":
			return nil, fmt.Errorf("%s: row %s: expect %q", path, key, r.Expect)
		case (r.Tag == "control") != (r.Expect == "accept"), r.Tag == "control" && r.Case != controlCase:
			return nil, fmt.Errorf("%s: row %s: only the control (case %q) expects accept", path, key, controlCase)
		case seen[key]:
			return nil, fmt.Errorf("%s: case %s twice", path, key)
		}
		seen[key] = true
	}
	return f.Rows, nil
}

// ---- the circuits ---------------------------------------------------------------------------------------------------------------------------

// shape is one of the two circuits: how to compile it, read its cases, and where its keys and pins are.
type shape struct {
	name, vectors, stem, pkPin, vkPin string
	public                            int
	compile                           func() (constraint.ConstraintSystem, error)
	cases                             func(path string) (map[string]caseOf, error)
}

// caseOf is a vector case: its expectation and its assignment.
type caseOf struct {
	expect     string
	assignment frontend.Circuit
}

var shapes = map[string]shape{
	"one": {"one", "cases.json", "agc_payment", "PLONK_PK_SHA256", "PLONK_VK_SHA256", payment.PublicInputs, payment.Compile, func(path string) (map[string]caseOf, error) {
		v, err := payment.LoadVectors(path)
		if err != nil {
			return nil, err
		}
		out := map[string]caseOf{}
		for i := range v.Cases {
			out[v.Cases[i].Name] = caseOf{v.Cases[i].Expect, v.Cases[i].W.Assignment()}
		}
		return out, nil
	}},
	"two": {"two", "cases2.json", "agc_payment2", "PLONK2_PK_SHA256", "PLONK2_VK_SHA256", payment2.PublicInputs, payment2.Compile, func(path string) (map[string]caseOf, error) {
		v, err := payment2.LoadVectors(path)
		if err != nil {
			return nil, err
		}
		out := map[string]caseOf{}
		for i := range v.Cases {
			out[v.Cases[i].Name] = caseOf{v.Cases[i].Expect, v.Cases[i].W.Assignment()}
		}
		return out, nil
	}},
}

func fileSum(b []byte) string { s := sha256.Sum256(b); return hex.EncodeToString(s[:]) }

// pinsAndKeys finds toolchain/pins.env (explicit, or from the working directory as srs.FindPins does) and the committed vk directory.
func pinsAndKeys(pinsFlag, vkDirFlag string) (map[string]string, string, error) {
	pinsFile, err := srs.FindPins(pinsFlag)
	if err != nil {
		return nil, "", err
	}
	pins, err := srs.ReadPins(pinsFile)
	if err != nil {
		return nil, "", err
	}
	vkDir := vkDirFlag
	if vkDir == "" { // pins.env is <repo>/toolchain/pins.env, the committed keys <repo>/circuits/plonk/vk
		vkDir = filepath.Join(filepath.Dir(filepath.Dir(pinsFile)), "circuits", "plonk", "vk")
	}
	return pins, vkDir, nil
}

// loadKeys reads the REAL keys of a circuit from keysDir and holds each to its pin, and the vk to the committed file (as cmd/agc-prove-v2 does).
func loadKeys(sh shape, keysDir, vkDir string, pins map[string]string) (plonk.ProvingKey, plonk.VerifyingKey, error) {
	pkBytes, err := os.ReadFile(filepath.Join(keysDir, sh.stem+".pk"))
	if err != nil {
		return nil, nil, fmt.Errorf("%s: %w (make it with circuits/plonk/cmd/agc_prover/install.sh)", sh.name, err)
	}
	vkBytes, err := os.ReadFile(filepath.Join(keysDir, sh.stem+".vk"))
	if err != nil {
		return nil, nil, fmt.Errorf("%s: %w (make it with circuits/plonk/cmd/agc_prover/install.sh)", sh.name, err)
	}
	if pins[sh.pkPin] == "" || pins[sh.vkPin] == "" {
		return nil, nil, fmt.Errorf("%s: %s or %s is not in toolchain/pins.env", sh.name, sh.pkPin, sh.vkPin)
	}
	if got := fileSum(pkBytes); got != pins[sh.pkPin] {
		return nil, nil, fmt.Errorf("%s: %s.pk is %s, pinned %s=%s", sh.name, sh.stem, got, sh.pkPin, pins[sh.pkPin])
	}
	if got := fileSum(vkBytes); got != pins[sh.vkPin] {
		return nil, nil, fmt.Errorf("%s: %s.vk is %s, pinned %s=%s", sh.name, sh.stem, got, sh.vkPin, pins[sh.vkPin])
	}
	committed, err := os.ReadFile(filepath.Join(vkDir, sh.stem+".vk"))
	if err != nil || !bytes.Equal(committed, vkBytes) {
		return nil, nil, fmt.Errorf("%s: the installed %s.vk is not the committed circuits/plonk/vk/%s.vk (%v)", sh.name, sh.stem, sh.stem, err)
	}
	pk := plonk.NewProvingKey(ecc.BN254)
	if _, err := pk.ReadFrom(bytes.NewReader(pkBytes)); err != nil {
		return nil, nil, fmt.Errorf("%s: pk: %w", sh.name, err)
	}
	vk := plonk.NewVerifyingKey(ecc.BN254)
	if _, err := vk.ReadFrom(bytes.NewReader(vkBytes)); err != nil {
		return nil, nil, fmt.Errorf("%s: vk: %w", sh.name, err)
	}
	return pk, vk, nil
}

// outputDir resolves -out, symbolic links included, and refuses a directory inside a clone of this repository (any ancestor holding
// circuits/plonk/go.mod). The same rule as cmd/agc-prove-v2.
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
			return "", fmt.Errorf("refusing to write to %s: it is inside the repository %s; forced proofs are never committed", resolved, d)
		}
		if filepath.Dir(d) == d {
			return resolved, nil
		}
	}
}

// words renders public inputs as 32-byte big-endian hex words joined by commas.
func words(v fr.Vector) string {
	s := make([]string, len(v))
	for i := range v {
		b := v[i].Bytes()
		s[i] = hex.EncodeToString(b[:])
	}
	return strings.Join(s, ",")
}

// options is the parsed command line.
type options struct {
	circuit, out, cases, expect, testdata, keys, pins, vkDir string
}

func parseArgs(args []string, stderr io.Writer) (*options, error) {
	fs := flag.NewFlagSet("agc-cheat", flag.ContinueOnError)
	fs.SetOutput(stderr)
	o := &options{}
	fs.StringVar(&o.circuit, "circuit", "", "one or two")
	fs.StringVar(&o.out, "out", "", "the output directory, outside the repository")
	fs.StringVar(&o.cases, "case", "", "the vector case(s) to force, comma separated (default: every refuse row of -expect for the circuit)")
	fs.StringVar(&o.expect, "expect", "testdata/cheat_expect.json", "the expectation table")
	fs.StringVar(&o.testdata, "testdata", "testdata", "the directory of cases.json and cases2.json")
	fs.StringVar(&o.keys, "keys", "", "the directory of agc_payment[2].{pk,vk} (default $AGC_PLONK_DIR, else ~/.agc-plonk)")
	fs.StringVar(&o.pins, "pins", "", "toolchain/pins.env (default: found from the working directory)")
	fs.StringVar(&o.vkDir, "vkdir", "", "the committed circuits/plonk/vk (default: beside the pins' repository)")
	if err := fs.Parse(args); err != nil {
		return nil, err
	}
	if fs.NArg() != 0 {
		return nil, fmt.Errorf("unexpected arguments: %v", fs.Args())
	}
	if _, ok := shapes[o.circuit]; !ok {
		return nil, fmt.Errorf("-circuit must be one or two, got %q", o.circuit)
	}
	if o.out == "" {
		return nil, errors.New("-out is required")
	}
	if o.keys == "" {
		o.keys = os.Getenv("AGC_PLONK_DIR")
	}
	if o.keys == "" {
		home, err := os.UserHomeDir()
		if err != nil {
			return nil, err
		}
		o.keys = filepath.Join(home, ".agc-plonk")
	}
	return o, nil
}

// forcedList is the control first, then the cases to force: -case, or every refuse row of the table for the circuit.
func forcedList(o *options) ([]string, error) {
	list := []string{controlCase}
	if o.cases != "" {
		for _, c := range strings.Split(o.cases, ",") {
			if c = strings.TrimSpace(c); c != "" && c != controlCase {
				list = append(list, c)
			}
		}
		return list, nil
	}
	rows, err := readExpect(o.expect)
	if err != nil {
		return nil, err
	}
	for _, r := range rows {
		if r.Circuit == o.circuit && r.Tag != "control" {
			list = append(list, r.Case)
		}
	}
	return list, nil
}

func main() { os.Exit(run(os.Args[1:], os.Stdout, os.Stderr)) }

// run is the program. The untagged build returns exitRefused before it reads anything.
func run(args []string, stdout, stderr io.Writer) int {
	if !cheatBuild {
		fmt.Fprintln(stderr, refusalText)
		return exitRefused
	}
	o, err := parseArgs(args, stderr)
	if err != nil {
		fmt.Fprintf(stderr, "agc-cheat: error: usage: %v\n%s\n", err, usageText)
		return exitUsage
	}
	code, err := force(o, stdout, stderr)
	if err != nil {
		fmt.Fprintf(stderr, "agc-cheat: error: %v\n", err)
	}
	return code
}

// force proves the control and every forced case, and writes the files.
func force(o *options, stdout, stderr io.Writer) (int, error) {
	logger.Set(zerolog.Nop())
	sh := shapes[o.circuit]
	dir, err := outputDir(o.out) // before any work: a refused directory costs nothing
	if err != nil {
		return exitFailed, err
	}
	list, err := forcedList(o)
	if err != nil {
		return exitFailed, err
	}
	cases, err := sh.cases(filepath.Join(o.testdata, sh.vectors))
	if err != nil {
		return exitFailed, err
	}
	for i, name := range list {
		c, ok := cases[name]
		want := "refuse"
		if i == 0 {
			want = "accept"
		}
		if !ok || c.expect != want {
			return exitFailed, fmt.Errorf("%s: case %q is not a %q case of %s", sh.name, name, want, sh.vectors)
		}
	}
	pins, vkDir, err := pinsAndKeys(o.pins, o.vkDir)
	if err != nil {
		return exitFailed, err
	}
	pk, vk, err := loadKeys(sh, o.keys, vkDir, pins)
	if err != nil {
		return exitFailed, err
	}
	ccs, err := sh.compile()
	if err != nil {
		return exitFailed, fmt.Errorf("%s: compile: %w", sh.name, err)
	}
	if err := os.MkdirAll(dir, 0o755); err != nil {
		return exitFailed, err
	}
	var tsv, log strings.Builder
	fmt.Fprintf(&log, "# agc-cheat, circuit %s: case, constraints the patched solver found unsatisfied (count, first id), quotient coefficients dropped above 3(n+2), gnark's in-process verdict\n", sh.name)
	findings := 0
	for i, name := range list {
		full, err := frontend.NewWitness(cases[name].assignment, ecc.BN254.ScalarField())
		if err != nil {
			return exitFailed, fmt.Errorf("%s %s: witness: %w", sh.name, name, err)
		}
		public, err := full.Public()
		if err != nil {
			return exitFailed, fmt.Errorf("%s %s: %w", sh.name, name, err)
		}
		cheatReset()
		proof, err := plonk.Prove(ccs, pk, full, backend.WithStatisticalZeroKnowledge())
		if err != nil {
			return exitFailed, fmt.Errorf("%s %s: the patched prover made no proof: %w (gap G3 if this is a forced case)", sh.name, name, err)
		}
		unsatisfied, dropped := cheatRecord()
		verdict := "accept"
		if plonk.Verify(proof, vk, public) != nil {
			verdict = "refuse"
		}
		var native bytes.Buffer
		if _, err := proof.WriteTo(&native); err != nil {
			return exitFailed, fmt.Errorf("%s %s: %w", sh.name, name, err)
		}
		wire, err := toWire(native.Bytes())
		if err != nil {
			return exitFailed, fmt.Errorf("%s %s: %w", sh.name, name, err)
		}
		vec := public.Vector().(fr.Vector)
		if len(vec) != sh.public {
			return exitFailed, fmt.Errorf("%s %s: %d public inputs, the circuit has %d", sh.name, name, len(vec), sh.public)
		}
		first := "-"
		if len(unsatisfied) > 0 {
			first = fmt.Sprint(unsatisfied[0])
		}
		fmt.Fprintf(&log, "%s\t%d\t%s\t%d\t%s\n", name, len(unsatisfied), first, dropped, verdict)
		if i == 0 {
			// the control: an honest witness the patched solver must find wholly satisfied, whose proof must verify
			if len(unsatisfied) != 0 || verdict != "accept" {
				return exitFailed, fmt.Errorf("%s: the CONTROL (%s) through the patched prover: %d unsatisfied constraints, gnark %s; the patch broke honest proving, so no refusal below would mean anything", sh.name, name, len(unsatisfied), verdict)
			}
		} else {
			if len(unsatisfied) == 0 {
				return exitFailed, fmt.Errorf("%s %s: the patched solver found every constraint satisfied: the witness is not false (the case or the patch is wrong)", sh.name, name)
			}
			if verdict == "accept" {
				findings++
				fmt.Fprintf(stderr, "agc-cheat: FINDING (R6): %s %s: a proof of a FALSE witness verifies under the pinned key in process\n", sh.name, name)
			}
		}
		fmt.Fprintf(&tsv, "%s\t%s\t%s\n", name, hex.EncodeToString(wire), words(vec))
		fmt.Fprintf(stdout, "%s %s: %d unsatisfied, %d quotient coefficients dropped, gnark %s\n", sh.name, name, len(unsatisfied), dropped, verdict)
	}
	if err := os.WriteFile(filepath.Join(dir, "forced-"+sh.name+".tsv"), []byte(tsv.String()), 0o644); err != nil {
		return exitFailed, err
	}
	if err := os.WriteFile(filepath.Join(dir, "cheat-"+sh.name+".log"), []byte(log.String()), 0o644); err != nil {
		return exitFailed, err
	}
	fmt.Fprintf(stdout, "wrote forced-%s.tsv and cheat-%s.log (%d proofs: the control and %d forced) to %s\n", sh.name, sh.name, len(list), len(list)-1, dir)
	if findings > 0 {
		return exitFinding, fmt.Errorf("%d forced proof(s) of %s verified: a finding, never a pass", findings, sh.name)
	}
	return exitOK, nil
}
