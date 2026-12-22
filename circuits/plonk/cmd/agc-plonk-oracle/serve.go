package main

// Story 18.21 (criterion 1, G2): the LIVE oracle. A test tool: one key, one request per line in, one verdict per line out. The Rust harness
// (plonk-verifier/tests/story_18_21_generated.rs) spawns it once per shape and asks gnark's `Verify` about inputs it generates, instead of reading
// precomputed verdicts from a corpus. `[CANDIDATE]`: nothing here clears I-9, and nothing in node/, wallet/ or any crate imports it.
//
//	agc-plonk-oracle serve -vk FILE
//
// A request is `<proof hex> <inputs>`: the proof is 1,024 hex characters for the 512 B form (framed into gnark's 520 B serialisation, as `Oracle.Verdict`
// does) or gnark's native 520 B form (1,040 hex characters), handed to gnark's own reader unchanged (`VerdictNative`) only if its two slice counts are
// (6, 0); every other length or count is refused before gnark's reader, which would size a slice from a hostile count (a bounded refusal, the same verdict). The inputs are 32-byte words in hex joined by commas, or `-` for none;
// they are read the way `fr.Element.SetBytes` reads them, REDUCED modulo r (`ReducedVector`), because gnark's `Verify` takes field elements and has no
// canonical-bytes rule of its own: a word `v + r` is `v` to gnark, which is the named asymmetry `input_k_plus_r` (the Rust verifier refuses it). A word
// that is not 32 bytes makes the whole request a refusal. The reply is `1` (gnark accepts) or `0` (gnark refuses). A line that is not a request (not two
// fields, not hex) is a fault of the caller: the oracle writes the reason to stderr and exits 2, so a harness bug is never read as a verdict.
// It exits 0 at the end of its input.

import (
	"bufio"
	"encoding/hex"
	"flag"
	"fmt"
	"io"
	"os"
	"strings"
)

func serve(args []string) {
	fs := flag.NewFlagSet("serve", flag.ExitOnError)
	vkPath := fs.String("vk", "", "the verifying key, in gnark's serialisation (circuits/plonk/vk/agc_payment.vk or agc_payment2.vk, or a test key)")
	fs.Parse(args)
	if *vkPath == "" {
		die("serve: -vk is required")
	}
	vkBytes, err := os.ReadFile(*vkPath)
	if err != nil {
		die("serve: %v", err)
	}
	o, err := NewOracle(vkBytes)
	if err != nil {
		die("serve: the key is refused by gnark's reader: %v", err)
	}
	if err := serveLines(o, os.Stdin, os.Stdout); err != nil {
		fmt.Fprintf(os.Stderr, "agc-plonk-oracle serve: %v\n", err)
		os.Exit(2)
	}
}

// serveLines answers every request line of `in` on `out`, flushing after each, so a caller can talk to it one line at a time.
func serveLines(o *Oracle, in io.Reader, out io.Writer) error {
	sc := bufio.NewScanner(in)
	sc.Buffer(make([]byte, 1<<16), 1<<22)
	w := bufio.NewWriter(out)
	n := 0
	for sc.Scan() {
		n++
		line := strings.TrimSpace(sc.Text())
		if line == "" {
			continue
		}
		v, err := answer(o, line)
		if err != nil {
			return fmt.Errorf("request %d: %v", n, err)
		}
		if v {
			w.WriteString("1\n")
		} else {
			w.WriteString("0\n")
		}
		if err := w.Flush(); err != nil {
			return err
		}
	}
	return sc.Err()
}

// answer is gnark's verdict on one request line; an error only for a line that is not a request.
func answer(o *Oracle, line string) (bool, error) {
	f := strings.Fields(line)
	if len(f) != 2 {
		return false, fmt.Errorf("want `<proof hex> <inputs hex,... or ->`, got %d fields", len(f))
	}
	proof, err := hex.DecodeString(f[0])
	if err != nil {
		return false, fmt.Errorf("proof: %v", err)
	}
	var in [][]byte
	if f[1] != "-" {
		for i, h := range strings.Split(f[1], ",") {
			b, err := hex.DecodeString(h)
			if err != nil {
				return false, fmt.Errorf("input %d: %v", i, err)
			}
			in = append(in, b)
		}
	}
	pub, ok := ReducedVector(in)
	if !ok {
		return false, nil // a word that is not 32 bytes: no field element, a refusal
	}
	if len(proof) == ProofLen {
		return o.VerdictNative(Frame(proof), pub), nil
	}
	// Any other length, and a 520 B form whose two slice counts are not (6, 0), is refused HERE, before gnark's reader: that reader sizes a slice
	// from the u32 count it reads (bytes 256..260 and the last four) before it reads the elements, so a hostile count would ask for gigabytes.
	// gnark would refuse every such input anyway (the input is not consumed exactly, or it runs out), so the verdict is the same, only bounded.
	if _, err := Unframe(proof); err != nil {
		return false, nil
	}
	return o.VerdictNative(proof, pub), nil
}
