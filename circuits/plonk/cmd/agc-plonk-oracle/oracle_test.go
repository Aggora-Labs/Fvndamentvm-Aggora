package main

import (
	"bytes"
	"encoding/hex"
	"os"
	"strings"
	"testing"

	"github.com/consensys/gnark-crypto/ecc/bn254/fr"
)

func TestFrameUnframeRoundTripAndRefusals(t *testing.T) {
	p := make([]byte, ProofLen)
	for i := range p {
		p[i] = byte(i * 7)
	}
	n := Frame(p)
	if len(n) != NativeLen {
		t.Fatalf("native length %d", len(n))
	}
	back, err := Unframe(n)
	if err != nil || !bytes.Equal(back, p) {
		t.Fatalf("round trip: %v", err)
	}
	for _, off := range []int{pointsEnd + 3, NativeLen - 1} {
		bad := append([]byte{}, n...)
		bad[off] ^= 1
		if _, err := Unframe(bad); err == nil {
			t.Errorf("a changed slice count at %d was accepted", off)
		}
	}
	if Frame(p[:511]) != nil {
		t.Error("a 511 B proof was framed")
	}
}

// The oracle needs no SRS to test its own plumbing: the toy circuit has its own throwaway tau.
func TestOracleVerdictsOnTheToyCircuit(t *testing.T) {
	proof, in, vk := toyCircuit()
	o, err := NewOracle(vk)
	if err != nil {
		t.Fatal(err)
	}
	if !o.Verdict(proof, in) {
		t.Fatal("gnark refuses the toy circuit's own proof")
	}
	// every bit of a few bytes, and every public input bit of one input
	for i := 0; i < 64; i++ {
		if o.Verdict(FlipBit(proof, i*8+i%8), in) {
			t.Errorf("a flipped proof bit %d verified", i*8+i%8)
		}
	}
	for j := 0; j < 256; j += 17 {
		c := make([][]byte, len(in))
		copy(c, in)
		c[3] = FlipBit(in[3], j)
		if o.Verdict(proof, c) {
			t.Errorf("a flipped input bit %d verified", j)
		}
	}
	// lengths: the format is exactly 512 B
	if o.Verdict(proof[:511], in) || o.Verdict(append(append([]byte{}, proof...), 0), in) {
		t.Error("a proof of the wrong length verified")
	}
	// gnark's own 520 B serialisation is accepted by the native reader
	pub, _ := PublicVector(in)
	if !o.VerdictNative(Frame(proof), pub) {
		t.Error("the native form is refused")
	}
	// an alias v + r: the canonical reader refuses it, the reducing reader accepts it
	alias := make([][]byte, len(in))
	copy(alias, in)
	alias[0] = AddModulus(in[0], fr.Modulus())
	if alias[0] == nil {
		t.Skip("v + r does not fit in 256 bits")
	}
	if o.Verdict(proof, alias) {
		t.Error("the canonical reader accepted v + r")
	}
	red, _ := ReducedVector(alias)
	if !o.VerdictNative(Frame(proof), red) {
		t.Error("the reducing reader refused v + r")
	}
}

// Story 18.21 (T1): the live oracle's line protocol, round-tripped on the toy circuit (its own throwaway tau: no SRS needed). Each reply must equal the
// verdict the oracle gives in process, one line per request, in order; a line that is not a request is an error, never a verdict.
func TestStory1821ServeAnswersEachLineWithGnarksVerdict(t *testing.T) {
	proof, in, vk := toyCircuit()
	o, err := NewOracle(vk)
	if err != nil {
		t.Fatal(err)
	}
	words := func(ws [][]byte) string {
		s := make([]string, len(ws))
		for i, w := range ws {
			s[i] = hex.EncodeToString(w)
		}
		return strings.Join(s, ",")
	}
	alias := make([][]byte, len(in))
	copy(alias, in)
	alias[0] = AddModulus(in[0], fr.Modulus())
	if alias[0] == nil {
		t.Fatal("v + r of the toy's first input does not fit in 256 bits: pick another input")
	}
	hugeCount := Frame(proof)
	hugeCount[pointsEnd], hugeCount[pointsEnd+1], hugeCount[pointsEnd+2], hugeCount[pointsEnd+3] = 0xff, 0xff, 0xff, 0xff
	type req struct {
		line string
		want string
	}
	reqs := []req{
		{hex.EncodeToString(proof) + " " + words(in), "1"},                   // the honest proof, the 512 B form
		{hex.EncodeToString(FlipBit(proof, 300)) + " " + words(in), "0"},     // one bit changed
		{hex.EncodeToString(Frame(proof)) + " " + words(in), "1"},            // gnark's own 520 B form
		{hex.EncodeToString(proof[:511]) + " " + words(in), "0"},             // a length gnark's reader refuses
		{hex.EncodeToString(hugeCount) + " " + words(in), "0"},               // a 520 B form whose claimed-value count is 2^32-1: refused, bounded
		{hex.EncodeToString(append(Frame(proof), 0)) + " " + words(in), "0"}, // 521 B: refused before gnark's reader
		{hex.EncodeToString(proof) + " " + words(alias), "1"},                // v + r: gnark reduces it (the named asymmetry input_k_plus_r)
		{hex.EncodeToString(proof) + " " + words(in[:len(in)-1]), "0"},       // one input short
		{hex.EncodeToString(proof) + " -", "0"},                              // no inputs
		{hex.EncodeToString(proof) + " " + words(in) + ",00", "0"},           // a word that is not 32 bytes
	}
	var sb strings.Builder
	for _, r := range reqs {
		sb.WriteString(r.line + "\n")
	}
	var out bytes.Buffer
	if err := serveLines(o, strings.NewReader(sb.String()), &out); err != nil {
		t.Fatal(err)
	}
	got := strings.Split(strings.TrimSpace(out.String()), "\n")
	if len(got) != len(reqs) {
		t.Fatalf("%d replies to %d requests", len(got), len(reqs))
	}
	for i, r := range reqs {
		if got[i] != r.want {
			t.Errorf("request %d: reply %q, want %q", i, got[i], r.want)
		}
	}
	// a line that is not a request is the caller's fault: an error, never a verdict
	for _, bad := range []string{"zz -\n", "onlyonefield\n", "00 01 02\n", hex.EncodeToString(proof) + " zz\n"} {
		var o2 bytes.Buffer
		if err := serveLines(o, strings.NewReader(bad), &o2); err == nil {
			t.Errorf("%q was answered %q instead of refused as a request", bad, o2.String())
		}
	}
}

// Story 18.20: the `verify` subcommand (verify.go) gives gnark's verdict per line and refuses a malformed line, a usage error or an input with no
// proof line ("no proofs read") with exit 2 and an empty stdout. The toy circuit has 10 public inputs, as the one-input payment circuit has, so it stands for `-circuit one` with no SRS.
func TestStory1820TheVerifySubcommandGivesGnarksVerdictPerLine(t *testing.T) {
	proof, in, vk := toyCircuit()
	vkFile := t.TempDir() + "/toy.vk"
	if err := os.WriteFile(vkFile, vk, 0o644); err != nil {
		t.Fatal(err)
	}
	line := func(name string, p []byte, in [][]byte) string {
		return name + "\t" + hex.EncodeToString(p) + "\t" + join(in) + "\n"
	}
	run := func(args []string, stdin string) (int, string, string) {
		var out, errb bytes.Buffer
		code := verifyCommand(args, strings.NewReader(stdin), &out, &errb)
		return code, out.String(), errb.String()
	}
	good := []string{"-circuit", "one", "-vk", vkFile}
	code, out, _ := run(good, "# a comment\n"+line("honest", proof, in)+"\n"+line("flipped", FlipBit(proof, 9), in))
	if code != 0 || out != "honest\taccept\nflipped\trefuse\n" {
		t.Fatalf("exit %d, stdout %q", code, out)
	}
	for name, c := range map[string]struct {
		args  []string
		stdin string
	}{
		"no circuit":           {[]string{"-vk", vkFile}, ""},
		"circuit three":        {[]string{"-circuit", "three", "-vk", vkFile}, ""},
		"no key":               {[]string{"-circuit", "one"}, ""},
		"the other shape":      {[]string{"-circuit", "two", "-vk", vkFile}, line("honest", proof, in)},
		"two fields":           {good, "honest\t" + hex.EncodeToString(proof) + "\n"},
		"a short proof":        {good, line("short", proof[:511], in)},
		"nine inputs":          {good, line("nine", proof, in[:9])},
		"a short word":         {good, "w\t" + hex.EncodeToString(proof) + "\t" + strings.Repeat("00,", 9) + "00\n"},
		"bad hex after a good": {good, line("honest", proof, in) + "bad\t" + strings.Repeat("zz", 512) + "\t" + join(in) + "\n"},
	} {
		if code, out, errs := run(c.args, c.stdin); code != 2 || out != "" || errs == "" {
			t.Errorf("%s: exit %d, stdout %q, stderr %q; want exit 2, an empty stdout and a reason", name, code, out, errs)
		}
	}
	// no proof line at all is not "every proof judged": exit 2, "no proofs read" on stderr, nothing on stdout
	for name, stdin := range map[string]string{
		"an empty stdin":               "",
		"only blank and comment lines": "\n# a comment\n\n",
	} {
		if code, out, errs := run(good, stdin); code != 2 || out != "" || !strings.Contains(errs, "no proofs read") {
			t.Errorf("%s: exit %d, stdout %q, stderr %q; want exit 2, an empty stdout and \"no proofs read\"", name, code, out, errs)
		}
	}
}
