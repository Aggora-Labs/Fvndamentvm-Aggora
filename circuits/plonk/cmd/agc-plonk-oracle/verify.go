package main

// Story 18.20 (criteria 4 and 5): gnark's verdict on proofs given as text, for the tests of the Rust side.
//
//	agc-plonk-oracle verify -circuit one|two -vk FILE  < lines
//
// Each line on stdin is `name<TAB>proof<TAB>inputs`: the proof in the 512 B form as 1,024 hex characters, the public inputs as 32-byte big-endian
// words in hex (64 characters each) joined by commas, exactly the circuit's count (10 or 13). Blank lines and lines starting with `#` are skipped.
// Every line is read first; then for each, in order, stdout gets `name<TAB>accept` or `name<TAB>refuse`: gnark v0.16.4's Verify of the proof
// reframed to its 520 B serialisation, under the key in FILE, with the words read canonically (a word >= r is refused, as Oracle.Verdict does).
// Exit 0 when every line parsed and there was at least one; exit 2, with nothing on stdout and a reason on stderr, on a usage error, a key whose public-input
// count is not the circuit's (the key's digest is NOT checked here: the caller passes the committed vk), a malformed line, or no proof line at all ("no proofs read": an empty stdin, or only blank and `#` lines).
// This runs in the REAL, unpatched tree: it is the judge of the cheating prover's proofs, never built from the patched copy.

import (
	"bufio"
	"bytes"
	"encoding/hex"
	"errors"
	"flag"
	"fmt"
	"io"
	"os"
	"strings"

	"agc.local/plonk/payment"
	"agc.local/plonk/payment2"
)

// verifyLine is one parsed input line.
type verifyLine struct {
	name   string
	proof  []byte
	inputs [][]byte
}

// parseVerifyLines reads every line of r; public is the circuit's input count.
func parseVerifyLines(r io.Reader, public int) ([]verifyLine, error) {
	var out []verifyLine
	sc := bufio.NewScanner(r)
	sc.Buffer(make([]byte, 1<<20), 1<<24)
	for n := 1; sc.Scan(); n++ {
		text := strings.TrimRight(sc.Text(), "\r")
		if strings.TrimSpace(text) == "" || strings.HasPrefix(text, "#") {
			continue
		}
		f := strings.Split(text, "\t")
		if len(f) != 3 {
			return nil, fmt.Errorf("line %d: %d tab-separated fields, want 3 (name, proof, inputs)", n, len(f))
		}
		if f[0] == "" || strings.ContainsAny(f[0], " \t") {
			return nil, fmt.Errorf("line %d: an empty name or one with a space", n)
		}
		if len(f[1]) != 2*ProofLen {
			return nil, fmt.Errorf("line %d (%s): the proof is %d hex characters, want %d", n, f[0], len(f[1]), 2*ProofLen)
		}
		proof, err := hex.DecodeString(f[1])
		if err != nil {
			return nil, fmt.Errorf("line %d (%s): the proof: %v", n, f[0], err)
		}
		ws := strings.Split(f[2], ",")
		if len(ws) != public {
			return nil, fmt.Errorf("line %d (%s): %d public inputs, the circuit has %d", n, f[0], len(ws), public)
		}
		inputs := make([][]byte, len(ws))
		for i, w := range ws {
			if len(w) != 64 {
				return nil, fmt.Errorf("line %d (%s): input %d is %d hex characters, want 64", n, f[0], i, len(w))
			}
			if inputs[i], err = hex.DecodeString(w); err != nil {
				return nil, fmt.Errorf("line %d (%s): input %d: %v", n, f[0], i, err)
			}
		}
		out = append(out, verifyLine{f[0], proof, inputs})
	}
	return out, sc.Err()
}

// verifyCommand is the subcommand; it returns the exit status.
func verifyCommand(args []string, stdin io.Reader, stdout, stderr io.Writer) int {
	usage := func(err error) int {
		fmt.Fprintf(stderr, "agc-plonk-oracle: verify: %v\nusage: agc-plonk-oracle verify -circuit one|two -vk FILE < lines\n", err)
		return 2
	}
	fs := flag.NewFlagSet("verify", flag.ContinueOnError)
	fs.SetOutput(stderr)
	circuit := fs.String("circuit", "", "one or two")
	vkFile := fs.String("vk", "", "the verifying key, gnark's serialisation (circuits/plonk/vk/agc_payment.vk or agc_payment2.vk)")
	if err := fs.Parse(args); err != nil {
		return usage(err)
	}
	if fs.NArg() != 0 {
		return usage(fmt.Errorf("unexpected arguments %v", fs.Args()))
	}
	public := map[string]int{"one": payment.PublicInputs, "two": payment2.PublicInputs}[*circuit]
	if public == 0 {
		return usage(fmt.Errorf("-circuit must be one or two, got %q", *circuit))
	}
	if *vkFile == "" {
		return usage(errors.New("-vk is required"))
	}
	vkBytes, err := os.ReadFile(*vkFile)
	if err != nil {
		return usage(err)
	}
	o, err := NewOracle(vkBytes)
	if err != nil {
		return usage(fmt.Errorf("%s: not a verifying key: %v", *vkFile, err))
	}
	if got := int(o.vk.NbPublicVariables); got != public {
		return usage(fmt.Errorf("%s has %d public inputs; circuit %s has %d", *vkFile, got, *circuit, public))
	}
	lines, err := parseVerifyLines(stdin, public)
	if err != nil {
		return usage(err)
	}
	if len(lines) == 0 {
		// an empty input (or only blanks and comments) is a broken pipe upstream, never "every proof judged"
		return usage(errors.New("no proofs read: stdin held no proof line"))
	}
	var out bytes.Buffer
	for _, l := range lines {
		verdict := "refuse"
		if o.Verdict(l.proof, l.inputs) {
			verdict = "accept"
		}
		fmt.Fprintf(&out, "%s\t%s\n", l.name, verdict)
	}
	if _, err := stdout.Write(out.Bytes()); err != nil {
		fmt.Fprintf(stderr, "agc-plonk-oracle: verify: %v\n", err)
		return 1
	}
	return 0
}
