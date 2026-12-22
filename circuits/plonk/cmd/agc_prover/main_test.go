package main

import (
	"bytes"
	"crypto/sha256"
	"encoding/binary"
	"encoding/hex"
	"encoding/json"
	"github.com/consensys/gnark-crypto/ecc/bn254/fr"
	"github.com/consensys/gnark-crypto/ecc/bn254/kzg"
	plonkbn "github.com/consensys/gnark/backend/plonk/bn254"
	"math/big"
	"os"
	"os/exec"
	"path/filepath"
	"regexp"
	"runtime"
	"strings"
	"testing"

	"agc.local/plonk/payment"
	"agc.local/plonk/srs"
)

// Every error name has its own exit code and is a name (lowercase letters and underscores), never a sentence.
func TestErrorNamesAreDistinctNamesWithDistinctCodes(t *testing.T) {
	seen := map[int]string{}
	name := regexp.MustCompile(`^[a-z_]{1,40}$`)
	for n, c := range errorCodes {
		if !name.MatchString(n) {
			t.Errorf("%q is not a name", n)
		}
		if c == 0 {
			t.Errorf("%q has exit code 0", n)
		}
		if o, dup := seen[c]; dup {
			t.Errorf("%q and %q share exit code %d", n, o, c)
		}
		seen[c] = n
	}
}

// The prover's only outputs are the framed reply on stdout and `fail`'s fixed name on stderr: no source line formats an error or a value to either.
// (The witness holds the spending key; gnark, strconv and encoding/json all put the offending value in their messages.)
func TestNothingButNamesAndTheReplyIsEverWritten(t *testing.T) {
	src, err := os.ReadFile("main.go")
	if err != nil {
		t.Fatal(err)
	}
	for i, line := range strings.Split(string(src), "\n") {
		code := strings.TrimSpace(line)
		if strings.HasPrefix(code, "//") {
			continue
		}
		for _, bad := range []string{"err.Error()", "\"log\"", "%v", "%+v", "%#v", "Println(", "fmt.Print(", "fmt.Printf(", "os.Stdout.WriteString", "WriteFile(", "os.Create(", "os.OpenFile(", "os.CreateTemp(", "MkdirTemp("} {
			if strings.Contains(code, bad) {
				t.Errorf("main.go:%d: %q: the prover must write only a fixed error name and the reply", i+1, bad)
			}
		}
		if strings.Contains(code, "Fprintf(os.Stderr") && !strings.Contains(code, `"agc_prover: error: %s\n", name`) {
			t.Errorf("main.go:%d: stderr gets anything but the fixed name line", i+1)
		}
	}
}

func TestUnframeStripsExactlyTheTwoCountsAndRefusesAnythingElse(t *testing.T) {
	n := make([]byte, nativeLen)
	for i := range n {
		n[i] = byte(i)
	}
	binary.BigEndian.PutUint32(n[pointsEnd:], 6)
	binary.BigEndian.PutUint32(n[nativeLen-4:], 0)
	p, err := unframe(n)
	if err != nil || len(p) != proofLen {
		t.Fatalf("a well-formed native proof: %v, %d bytes", err, len(p))
	}
	if !bytes.Equal(p[:pointsEnd], n[:pointsEnd]) || !bytes.Equal(p[pointsEnd:], n[pointsEnd+4:nativeLen-4]) {
		t.Fatal("unframe moved bytes")
	}
	if _, err := unframe(n[:nativeLen-1]); err == nil {
		t.Fatal("a short proof was unframed")
	}
	bad := append([]byte{}, n...)
	binary.BigEndian.PutUint32(bad[pointsEnd:], 7)
	if _, err := unframe(bad); err == nil {
		t.Fatal("a wrong claimed-values count was unframed")
	}
	bad = append([]byte{}, n...)
	binary.BigEndian.PutUint32(bad[nativeLen-4:], 1)
	if _, err := unframe(bad); err == nil {
		t.Fatal("a wrong commitments count was unframed")
	}
}

func validWitnessJSON(t *testing.T) []byte {
	t.Helper()
	b, err := os.ReadFile("../../testdata/cases.json")
	if err != nil {
		t.Fatal(err)
	}
	var v struct {
		Cases []struct {
			Name string          `json:"name"`
			W    json.RawMessage `json:"w"`
		} `json:"cases"`
	}
	if err := json.Unmarshal(b, &v); err != nil {
		t.Fatal(err)
	}
	for _, c := range v.Cases {
		if c.Name == "valid" {
			return c.W
		}
	}
	t.Fatal("no valid case")
	return nil
}

func TestParseWitnessRejectsAnythingAfterTheObject(t *testing.T) {
	w := validWitnessJSON(t)
	if _, ok := parseWitness(w, circuits["one"]); !ok {
		t.Fatal("the valid case is refused")
	}
	if _, ok := parseWitness(append(append([]byte{}, w...), '\n', ' '), circuits["one"]); !ok {
		t.Fatal("trailing whitespace is not a token")
	}
	for _, tail := range []string{"}", "x", " {}", "{\"root\":\"1\"}", "]", "0", "\"s\""} {
		if _, ok := parseWitness(append(append([]byte{}, w...), tail...), circuits["one"]); ok {
			t.Errorf("trailing %q was accepted", tail)
		}
	}
	if _, ok := parseWitness([]byte(`{"nope":1}`), circuits["one"]); ok {
		t.Error("an unknown field was accepted")
	}
	if _, ok := parseWitness([]byte(`{"root":"0xZZ"}`), circuits["one"]); ok {
		t.Error("a malformed number was accepted")
	}
}

func TestIsHex64(t *testing.T) {
	good := strings.Repeat("ab", 32)
	if !isHex64(good) || !isHex64(strings.ToUpper(good)) {
		t.Fatal("a sha256 hex is refused")
	}
	for _, bad := range []string{"", good[:63], good + "0", strings.Repeat("zz", 32), strings.Repeat("g", 64), " " + good[1:]} {
		if isHex64(bad) {
			t.Errorf("%q accepted", bad)
		}
	}
}

// The key_wrong_circuit branch: a key of another shape (public inputs, domain, commitments) is refused, the payment's shape is not.
func TestKeyShapeOK(t *testing.T) {
	ok := &plonkbn.VerifyingKey{Size: 65536, NbPublicVariables: 10}
	if !keyShapeOK(ok, 57872+10, 10) {
		t.Fatal("the payment shape is refused")
	}
	for name, vk := range map[string]*plonkbn.VerifyingKey{
		"9 public inputs":  {Size: 65536, NbPublicVariables: 9},
		"11 public inputs": {Size: 65536, NbPublicVariables: 11},
		"a small domain":   {Size: 1024, NbPublicVariables: 10},
		"a big domain":     {Size: 131072, NbPublicVariables: 10},
		"a commitment":     {Size: 65536, NbPublicVariables: 10, Qcp: make([]kzg.Digest, 1)},
	} {
		if keyShapeOK(vk, 57872+10, 10) {
			t.Errorf("%s accepted", name)
		}
	}
}

// Story 14.7: the selector is closed, and each circuit's witness is read in its own format only.
func TestTheSelectorIsClosedAndWitnessesAreNotInterchangeable(t *testing.T) {
	if len(circuits) != 2 || circuits["one"].public != 10 || circuits["two"].public != 13 {
		t.Fatalf("the circuit set is not {one: 10, two: 13}: %d circuits", len(circuits))
	}
	one := validWitnessJSON(t)
	if _, ok := parseWitness(one, circuits["two"]); ok {
		t.Error("a one-input witness was read as a two-input witness")
	}
	v, err := os.ReadFile("../../testdata/cases2.json")
	if err != nil {
		t.Fatal(err)
	}
	var f struct {
		Cases []struct {
			Name string          `json:"name"`
			W    json.RawMessage `json:"w"`
		} `json:"cases"`
	}
	if err := json.Unmarshal(v, &f); err != nil {
		t.Fatal(err)
	}
	var w2 []byte
	for _, c := range f.Cases {
		if c.Name == "valid" {
			w2 = c.W
		}
	}
	if _, ok := parseWitness(w2, circuits["two"]); !ok {
		t.Fatal("the two-input valid case is refused")
	}
	if _, ok := parseWitness(w2, circuits["one"]); ok {
		t.Error("a two-input witness was read as a one-input witness")
	}
}

func TestKeyShapeOKForTheTwoInputCircuit(t *testing.T) {
	if !keyShapeOK(&plonkbn.VerifyingKey{Size: 131072, NbPublicVariables: 13}, 106454+13, 13) {
		t.Fatal("the two-input shape is refused")
	}
	for name, vk := range map[string]*plonkbn.VerifyingKey{
		"the one-input shape":             {Size: 65536, NbPublicVariables: 10},
		"13 inputs, the one-input domain": {Size: 65536, NbPublicVariables: 13},
		"10 inputs, the two-input domain": {Size: 131072, NbPublicVariables: 10},
	} {
		if keyShapeOK(vk, 106454+13, 13) {
			t.Errorf("%s accepted as the two-input key", name)
		}
	}
}

// pinned reads one value of toolchain/pins.env.
func pinned(t *testing.T, key string) string {
	t.Helper()
	path, err := srs.FindPins()
	if err != nil {
		t.Fatal(err)
	}
	m, err := srs.ReadPins(path)
	if err != nil {
		t.Fatal(err)
	}
	if m[key] == "" {
		t.Fatalf("%s is not in pins.env", key)
	}
	return m[key]
}

// caseWitness is the witness JSON of one named case of a vector file.
func caseWitness(t *testing.T, file, name string) []byte {
	t.Helper()
	b, err := os.ReadFile(file)
	if err != nil {
		t.Fatal(err)
	}
	var v struct {
		Cases []struct {
			Name   string          `json:"name"`
			Expect string          `json:"expect"`
			W      json.RawMessage `json:"w"`
		} `json:"cases"`
	}
	if err := json.Unmarshal(b, &v); err != nil {
		t.Fatal(err)
	}
	for _, c := range v.Cases {
		if c.Name == name {
			return c.W
		}
	}
	t.Fatalf("no case %q in %s", name, file)
	return nil
}

// TestStory247aTheThiefWitnessIsRefusedByTheProver (D-909 section 2 item 2, DW-1896): the THIEF's witness, the victim's note in the tree and the nullifier
// H(thief_sk, victim_commitment, r), is refused by the real binary, the pinned `agc_prover` of AGC_PLONK_DIR under the real keys: the exit status and the one
// line of stderr are `witness_unsatisfied`, and stdout is empty. One input: `freed_pk_at_commitment`; two inputs, the thief on either input: `freed_pk_at_commitment_a`
// and `_b` (the other input is the thief's own). The control is the honest `valid` witness of each circuit, which proves. The installed binary is first held to
// AGC_PROVER_SHA256 and the keys to their pins, so this is the shipped prover and the shipped keys, never a stand-in.
func TestStory247aTheThiefWitnessIsRefusedByTheProver(t *testing.T) {
	dir := os.Getenv("AGC_PLONK_DIR")
	if dir == "" {
		home, _ := os.UserHomeDir()
		dir = filepath.Join(home, ".agc-plonk")
	}
	sum := func(path string) string {
		b, err := os.ReadFile(path)
		if err != nil {
			t.Fatalf("prerequisite missing: %v (circuits/plonk/cmd/agc_prover/install.sh makes it)", err)
		}
		s := sha256.Sum256(b)
		return hex.EncodeToString(s[:])
	}
	if got, want := sum(filepath.Join(dir, "agc_prover")), pinned(t, "AGC_PROVER_SHA256"); got != want {
		t.Fatalf("the installed agc_prover is %s, the pin is %s: run install.sh", got, want)
	}
	for _, c := range []struct {
		circuit, stem, pk, vk, file string
		thieves                     []string
		public                      int
	}{
		{"one", "agc_payment", "PLONK_PK_SHA256", "PLONK_VK_SHA256", "../../testdata/cases.json", []string{"freed_pk_at_commitment"}, 10},
		{"two", "agc_payment2", "PLONK2_PK_SHA256", "PLONK2_VK_SHA256", "../../testdata/cases2.json", []string{"freed_pk_at_commitment_a", "freed_pk_at_commitment_b"}, 13},
	} {
		pkFile, vkFile := filepath.Join(dir, c.stem+".pk"), filepath.Join(dir, c.stem+".vk")
		if sum(pkFile) != pinned(t, c.pk) || sum(vkFile) != pinned(t, c.vk) {
			t.Fatalf("%s: the installed keys are not the pinned ones: run install.sh", c.circuit)
		}
		run := func(witness []byte) (stdout, stderr []byte, code int) {
			cmd := exec.Command(filepath.Join(dir, "agc_prover"), "-circuit", c.circuit, "-pk", pkFile, "-vk", vkFile,
				"-pk-sha256", pinned(t, c.pk), "-vk-sha256", pinned(t, c.vk))
			cmd.Stdin = bytes.NewReader(witness)
			var so, se bytes.Buffer
			cmd.Stdout, cmd.Stderr = &so, &se
			err := cmd.Run()
			if ee, ok := err.(*exec.ExitError); ok {
				return so.Bytes(), se.Bytes(), ee.ExitCode()
			} else if err != nil {
				t.Fatal(err)
			}
			return so.Bytes(), se.Bytes(), 0
		}
		for _, thief := range c.thieves {
			out, errOut, code := run(caseWitness(t, c.file, thief))
			if code != errorCodes["witness_unsatisfied"] || strings.TrimSpace(string(errOut)) != "agc_prover: error: witness_unsatisfied" || len(out) != 0 {
				t.Errorf("%s/%s: the thief's witness was not refused as witness_unsatisfied: exit %d, stderr %q, %d B of stdout", c.circuit, thief, code, errOut, len(out))
			}
		}
		out, errOut, code := run(caseWitness(t, c.file, "valid"))
		if code != 0 || len(out) != 4+proofLen+4+32*c.public {
			t.Errorf("%s: the honest witness (control) did not prove: exit %d, stderr %q, %d B of stdout", c.circuit, code, errOut, len(out))
		}
	}
}

// TestStory247aAWrongKOrAStaleAgeWitnessIsRefusedByTheProver (D-910 section 2 item 5): the wire attacks `wrong_k_no_decay`, `k_wrong_index` and `k_foreign` of the old
// payment (a forged k on the wire) cannot exist any more, because the age and k are private witness. What replaced them is the circuit refusing them as CASES, and
// this holds it at the shipped binary: the installed `agc_prover` of AGC_PLONK_DIR, under the pinned keys, refuses each of these witnesses with the exit status and the
// one line of stderr `witness_unsatisfied`, and prints nothing on stdout, exactly as for the thief's witness. One input: a k that is another age's (`k_of_another_age`),
// the right k plus 1 (`k_plus_1`) and a k-table path that is not the claimed age's (`wrong_k_path`, `k_path_of_another_age`), and an age one too low or one too high
// (`age_one_below`, `age_one_above`: a stale age, the note's age as of another epoch). Two inputs: the same for each input (`k_a_...`, `wrong_k_path_a`, `age_a_...`, and
// the `b` ones). The control is each circuit's honest `valid` witness, which proves.
func TestStory247aAWrongKOrAStaleAgeWitnessIsRefusedByTheProver(t *testing.T) {
	dir := os.Getenv("AGC_PLONK_DIR")
	if dir == "" {
		home, _ := os.UserHomeDir()
		dir = filepath.Join(home, ".agc-plonk")
	}
	sum := func(path string) string {
		b, err := os.ReadFile(path)
		if err != nil {
			t.Fatalf("prerequisite missing: %v (circuits/plonk/cmd/agc_prover/install.sh makes it)", err)
		}
		s := sha256.Sum256(b)
		return hex.EncodeToString(s[:])
	}
	if got, want := sum(filepath.Join(dir, "agc_prover")), pinned(t, "AGC_PROVER_SHA256"); got != want {
		t.Fatalf("the installed agc_prover is %s, the pin is %s: run install.sh", got, want)
	}
	for _, c := range []struct {
		circuit, stem, pk, vk, file string
		attacks                     []string
		public                      int
	}{
		{"one", "agc_payment", "PLONK_PK_SHA256", "PLONK_VK_SHA256", "../../testdata/cases.json",
			[]string{"k_of_another_age", "k_plus_1", "k_minus_1", "wrong_k_path", "k_path_of_another_age", "age_one_below", "age_one_above"}, 10},
		{"two", "agc_payment2", "PLONK2_PK_SHA256", "PLONK2_VK_SHA256", "../../testdata/cases2.json",
			[]string{"k_a_of_another_age", "k_a_plus_1", "wrong_k_path_a", "age_a_one_below", "age_a_one_above",
				"k_b_of_another_age", "k_b_plus_1", "wrong_k_path_b", "age_b_one_below", "age_b_one_above"}, 13},
	} {
		pkFile, vkFile := filepath.Join(dir, c.stem+".pk"), filepath.Join(dir, c.stem+".vk")
		if sum(pkFile) != pinned(t, c.pk) || sum(vkFile) != pinned(t, c.vk) {
			t.Fatalf("%s: the installed keys are not the pinned ones: run install.sh", c.circuit)
		}
		run := func(witness []byte) (stdout, stderr []byte, code int) {
			cmd := exec.Command(filepath.Join(dir, "agc_prover"), "-circuit", c.circuit, "-pk", pkFile, "-vk", vkFile,
				"-pk-sha256", pinned(t, c.pk), "-vk-sha256", pinned(t, c.vk))
			cmd.Stdin = bytes.NewReader(witness)
			var so, se bytes.Buffer
			cmd.Stdout, cmd.Stderr = &so, &se
			err := cmd.Run()
			if ee, ok := err.(*exec.ExitError); ok {
				return so.Bytes(), se.Bytes(), ee.ExitCode()
			} else if err != nil {
				t.Fatal(err)
			}
			return so.Bytes(), se.Bytes(), 0
		}
		for _, attack := range c.attacks {
			out, errOut, code := run(caseWitness(t, c.file, attack))
			if code != errorCodes["witness_unsatisfied"] || strings.TrimSpace(string(errOut)) != "agc_prover: error: witness_unsatisfied" || len(out) != 0 {
				t.Errorf("%s/%s: the forged-k or stale-age witness was not refused as witness_unsatisfied: exit %d, stderr %q, %d B of stdout", c.circuit, attack, code, errOut, len(out))
			}
		}
		out, errOut, code := run(caseWitness(t, c.file, "valid"))
		if code != 0 || len(out) != 4+proofLen+4+32*c.public {
			t.Errorf("%s: the honest witness (control) did not prove: exit %d, stderr %q, %d B of stdout", c.circuit, code, errOut, len(out))
		}
	}
}

// story1820InstalledProverOne is the shipped one-input prover, held exactly as the Story 24.7a tests hold it (R5): the `agc_prover` of AGC_PLONK_DIR
// (default ~/.agc-plonk) equal to AGC_PROVER_SHA256 and the one-input keys equal to their pins, or the test FAILS naming install.sh. It returns a runner
// that feeds one witness on stdin and gives back stdout, stderr and the exit status.
func story1820InstalledProverOne(t *testing.T) func(witness []byte) (stdout, stderr []byte, code int) {
	t.Helper()
	dir := os.Getenv("AGC_PLONK_DIR")
	if dir == "" {
		home, _ := os.UserHomeDir()
		dir = filepath.Join(home, ".agc-plonk")
	}
	sum := func(path string) string {
		b, err := os.ReadFile(path)
		if err != nil {
			t.Fatalf("prerequisite missing: %v (circuits/plonk/cmd/agc_prover/install.sh makes it)", err)
		}
		s := sha256.Sum256(b)
		return hex.EncodeToString(s[:])
	}
	if got, want := sum(filepath.Join(dir, "agc_prover")), pinned(t, "AGC_PROVER_SHA256"); got != want {
		t.Fatalf("the installed agc_prover is %s, the pin is %s: run install.sh", got, want)
	}
	pkFile, vkFile := filepath.Join(dir, "agc_payment.pk"), filepath.Join(dir, "agc_payment.vk")
	pkSum, vkSum := pinned(t, "PLONK_PK_SHA256"), pinned(t, "PLONK_VK_SHA256")
	if sum(pkFile) != pkSum || sum(vkFile) != vkSum {
		t.Fatal("one: the installed keys are not the pinned ones: run install.sh")
	}
	return func(witness []byte) ([]byte, []byte, int) {
		cmd := exec.Command(filepath.Join(dir, "agc_prover"), "-circuit", "one", "-pk", pkFile, "-vk", vkFile, "-pk-sha256", pkSum, "-vk-sha256", vkSum)
		cmd.Stdin = bytes.NewReader(witness)
		var so, se bytes.Buffer
		cmd.Stdout, cmd.Stderr = &so, &se
		err := cmd.Run()
		if ee, ok := err.(*exec.ExitError); ok {
			return so.Bytes(), se.Bytes(), ee.ExitCode()
		} else if err != nil {
			t.Fatal(err)
		}
		return so.Bytes(), se.Bytes(), 0
	}
}

// TestStory1820TheWitnessReaderIsOneLegalForm (Story 18.20 criterion 6, rows C6-a and C6-b; GAP G4; C6-a RE-PINNED by Story 18.22): what `agc_prover`'s witness
// reader does with each form the epic lists, PINNED under the row's own name. The reader is `parseWitness`/`decodeOne` (main.go: since Story 18.22 first the
// pre-scan `scanWitness`, one text for each number and no repeated key; then one JSON object, unknown fields refused, nothing after it, a panic of the parser
// recovered) and `payment.Witness.Assignment` (assign.go: a path of the wrong length and a hex string of the wrong length panic).
//
// C6-a (the number's form, a duplicated key): REFUSED as `witness_malformed`, a deliberate re-pin of a pinned verdict (DW-2235, D-915 Q2, Story 18.22), never
// a weakening. Each row shows it twice: (1) in process, the literal form of the row goes through `parseWitness` and is refused; (2) on the SHIPPED binary under
// the pinned keys, the honest fee 1000 written in that form is exit 22, the one stderr line `agc_prover: error: witness_malformed`, and nothing on stdout.
// History (Story 18.20's verdicts, kept one sentence each): a value at or above p was ACCEPTED and read as its residue (p as 0, p+1 as 1, 1000+p proved as the
// fee 1000); a negative value was ACCEPTED as its residue (-1 as p-1, 1000-p proved as 1000); a `+` sign was ACCEPTED (`+5` as 5, `+1000` proved); a `_`
// between digits was ACCEPTED (`1_0` as 10, `1_000` proved); a duplicated key was ACCEPTED with the last value kept (a wrong fee 1 then 1000 proved as 1000);
// a `0x` prefix was ACCEPTED as hexadecimal (`0x3e8` as 1000, proved); a leading `0` was ACCEPTED as OCTAL (`010` as 8, `01750` proved as 1000); and the
// duplicate in the dangerous order (the honest fee first, a wrong fee 1 last) was read as the last value and refused by the solver as `witness_unsatisfied`.
// Now each of them stops at the reader, before the solver.
//
// C6-b (a path of 39 or 41 siblings, a hex string of the wrong length, an unknown field, a trailing token): `witness_malformed` (exit 22), one stderr line,
// stdout empty, and the in-process reader refuses the same bytes (so the refusal is the reader's and not frontend.NewWitness's or Public's). Unchanged.
//
// Cost: each binary run reads and hashes the 4 MB key and compiles the one-input circuit (seconds); one run proves (the honest control), the other thirteen stop
// at the reader. One input only here: the two-input witness goes through the same decodeOne, and Story 18.22's own tests hold both circuits.
func TestStory1820TheWitnessReaderIsOneLegalForm(t *testing.T) {
	const feeIndex = 6 // root, nullifier, out0, out1, epoch, city, FEE, owed, ct0, ct1 (payment.Circuit's public order; testdata/cases.json layout)
	const replyLen = 4 + proofLen + 4 + 32*10
	run := story1820InstalledProverOne(t)
	honest := bytes.TrimSpace(validWitnessJSON(t))
	if len(honest) < 2 || honest[0] != '{' || honest[len(honest)-1] != '}' {
		t.Fatal("the valid case is not one JSON object")
	}
	var base payment.Witness
	if !decodeOne(honest, &base) {
		t.Fatal("the valid case is refused by the reader")
	}
	fee, ok := new(big.Int).SetString(base.Fee, 10)
	if !ok || fee.Cmp(big.NewInt(1000)) != 0 {
		t.Fatalf("the valid case's fee is %q, this test writes the fee 1000 in other forms", base.Fee)
	}
	p := fr.Modulus()

	// withFee is the honest witness with only its `fee` string replaced (the other fields as decoded, re-encoded by encoding/json).
	withFee := func(s string) []byte {
		w := base
		w.Fee = s
		b, err := json.Marshal(&w)
		if err != nil {
			t.Fatal(err)
		}
		return b
	}
	// The honest control proves, and its fee word is 1000 (the public order assumed here).
	out, errOut, code := run(honest)
	if code != 0 || len(out) != replyLen {
		t.Fatalf("the honest witness (control) did not prove: exit %d, stderr %q, %d B of stdout", code, errOut, len(out))
	}
	if got := new(big.Int).SetBytes(out[4+proofLen+4+32*feeIndex : 4+proofLen+4+32*feeIndex+32]); got.Cmp(fee) != 0 {
		t.Fatalf("the honest reply's fee word is %s, not 1000: the public order assumed here is wrong", got)
	}
	// The same bytes re-encoded with the honest fee are read: withFee itself is not what is refused.
	if _, ok := parseWitness(withFee(base.Fee), circuits["one"]); !ok {
		t.Fatal("the honest witness re-encoded by encoding/json is refused: the rows below would not show the form's refusal")
	}
	// refusedInProcess: the in-process reader refuses the bytes.
	refusedInProcess := func(t *testing.T, raw []byte) {
		t.Helper()
		if _, ok := parseWitness(raw, circuits["one"]); ok {
			t.Error("the in-process reader accepted it (the verdict since Story 18.22 is: refused)")
		}
	}
	// malformed: the in-process reader refuses the bytes, and the shipped binary says witness_malformed (exit 22) on one stderr line with nothing on stdout.
	malformed := func(t *testing.T, raw []byte) {
		t.Helper()
		refusedInProcess(t, raw)
		out, errOut, code := run(raw)
		if code != errorCodes["witness_malformed"] || strings.TrimSpace(string(errOut)) != "agc_prover: error: witness_malformed" || len(out) != 0 {
			t.Errorf("not refused as witness_malformed: exit %d, stderr %q, %d B of stdout", code, errOut, len(out))
		}
	}

	// C6-a. Each row: REFUSED since Story 18.22 (was accepted: see the comment above).
	t.Run("C6-a a value at or above the modulus is witness_malformed (was accepted as its residue mod p; re-pinned by Story 18.22, D-915 Q2)", func(t *testing.T) {
		refusedInProcess(t, withFee(p.String()))                                  // the literal p
		refusedInProcess(t, withFee(new(big.Int).Add(p, big.NewInt(1)).String())) // p+1
		malformed(t, withFee(new(big.Int).Add(p, fee).String()))                  // 1000+p
	})
	t.Run("C6-a a negative value is witness_malformed (was accepted as its residue mod p; re-pinned by Story 18.22, D-915 Q2)", func(t *testing.T) {
		refusedInProcess(t, withFee("-1"))
		malformed(t, withFee(new(big.Int).Sub(fee, p).String())) // 1000-p
	})
	t.Run("C6-a a number with a plus sign is witness_malformed (was accepted; re-pinned by Story 18.22, D-915 Q2)", func(t *testing.T) {
		refusedInProcess(t, withFee("+5"))
		malformed(t, withFee("+1000"))
	})
	t.Run("C6-a a number with an underscore is witness_malformed (was accepted; re-pinned by Story 18.22, D-915 Q2)", func(t *testing.T) {
		refusedInProcess(t, withFee("1_0"))
		malformed(t, withFee("1_000"))
	})
	t.Run("C6-a a duplicated key is witness_malformed (was accepted with the last value kept; re-pinned by Story 18.22, D-915 Q2)", func(t *testing.T) {
		malformed(t, append([]byte(`{"fee":"1",`), honest[1:]...)) // a wrong fee, then the honest one
	})
	t.Run("C6-a a 0x base prefix on a short hex is witness_malformed (was accepted as hexadecimal; re-pinned by Story 18.22, D-915 Q2)", func(t *testing.T) {
		malformed(t, withFee("0x3e8")) // only `0x` and exactly 64 lower-case hex digits is a hex number
	})
	t.Run("C6-a a leading 0 is witness_malformed (was accepted and read as OCTAL; re-pinned by Story 18.22, D-915 Q2)", func(t *testing.T) {
		refusedInProcess(t, withFee("010")) // was 8, not 10
		malformed(t, withFee("01750"))      // was 1000 (octal), where a decimal reader would read 1,750
	})
	t.Run("C6-a a duplicated key in the dangerous order (honest first, wrong last) is witness_malformed (was read as the last value and refused by the solver as witness_unsatisfied; re-pinned by Story 18.22, D-915 Q2)", func(t *testing.T) {
		// The honest fee 1000, then a wrong fee 1 appended after it: the reader no longer keeps either, so the witness never reaches the solver.
		malformed(t, append(append([]byte{}, honest[:len(honest)-1]...), []byte(`,"fee":"1"}`)...))
	})

	// C6-b. Each row: witness_malformed.
	t.Run("C6-b a path of 39 siblings is witness_malformed", func(t *testing.T) {
		w := base
		w.Path = append([]string(nil), base.Path[:payment.TreeDepth-1]...)
		b, err := json.Marshal(&w)
		if err != nil {
			t.Fatal(err)
		}
		malformed(t, b)
	})
	t.Run("C6-b a path of 41 siblings is witness_malformed", func(t *testing.T) {
		w := base
		w.Path = append(append([]string(nil), base.Path...), base.Path[0])
		b, err := json.Marshal(&w)
		if err != nil {
			t.Fatal(err)
		}
		malformed(t, b)
	})
	t.Run("C6-b a hex string of the wrong length is witness_malformed", func(t *testing.T) {
		w := base
		w.Tag0 = base.Tag0[:2*(payment.TagLen-1)] // 3 bytes where the tag is 4
		b, err := json.Marshal(&w)
		if err != nil {
			t.Fatal(err)
		}
		malformed(t, b)
	})
	t.Run("C6-b an unknown field is witness_malformed", func(t *testing.T) {
		malformed(t, append([]byte(`{"nope":"1",`), honest[1:]...))
	})
	t.Run("C6-b a trailing token after the object is witness_malformed", func(t *testing.T) {
		malformed(t, append(append([]byte{}, honest...), " {}"...))
	})
}

// TestStory1820AMissingOrUnknownCircuitIsUsageFromTheBuiltBinary (Story 18.20 criterion 6, row C6-c; closes DW-828 by evidence): the circuit selector is closed
// on the BUILT binary, not only in the parser. The current source is built with `go build` (the Go toolchain running this test, the vendored modules) into a
// temporary directory and run with no `-circuit`, `-circuit three` and `-circuit ""`: each is exit 2, the one stderr line `agc_prover: error: usage`, nothing
// on stdout. Every other argument is well formed and the key files do not exist, so the control `-circuit one` on the same arguments goes past the selector
// and stops at `pk_missing` (exit 10): the usage refusal is the selector's.
func TestStory1820AMissingOrUnknownCircuitIsUsageFromTheBuiltBinary(t *testing.T) {
	dir := t.TempDir()
	bin := filepath.Join(dir, "agc_prover")
	goBin := filepath.Join(runtime.GOROOT(), "bin", "go")
	if _, err := os.Stat(goBin); err != nil {
		// A test binary built with -trimpath has no GOROOT: fall back to the `go` on PATH, and FAIL (R5) when there is none.
		found, lerr := exec.LookPath("go")
		if lerr != nil {
			t.Fatalf("no Go toolchain at %s (runtime.GOROOT()) nor on PATH: %v; run the test with $HOME/toolchains/go/bin first on PATH", goBin, lerr)
		}
		goBin = found
	}
	build := exec.Command(goBin, "build", "-o", bin, ".")
	var log bytes.Buffer
	build.Stdout, build.Stderr = &log, &log
	if err := build.Run(); err != nil {
		t.Fatalf("go build of agc_prover failed: %v\n%s", err, log.Bytes())
	}
	hex64 := strings.Repeat("00", 32)
	absent := filepath.Join(dir, "absent")
	keys := []string{"-pk", absent + ".pk", "-vk", absent + ".vk", "-pk-sha256", hex64, "-vk-sha256", hex64}
	run := func(args ...string) (stdout, stderr []byte, code int) {
		cmd := exec.Command(bin, append(append([]string{}, args...), keys...)...)
		var so, se bytes.Buffer
		cmd.Stdout, cmd.Stderr = &so, &se
		err := cmd.Run()
		if ee, ok := err.(*exec.ExitError); ok {
			return so.Bytes(), se.Bytes(), ee.ExitCode()
		} else if err != nil {
			t.Fatal(err)
		}
		return so.Bytes(), se.Bytes(), 0
	}
	for _, row := range []struct {
		name string
		args []string
	}{
		{"C6-c no -circuit is usage", nil},
		{"C6-c -circuit three is usage", []string{"-circuit", "three"}},
		{"C6-c -circuit empty is usage", []string{"-circuit", ""}},
	} {
		t.Run(row.name, func(t *testing.T) {
			out, errOut, code := run(row.args...)
			if code != errorCodes["usage"] || code != 2 || string(errOut) != "agc_prover: error: usage\n" || len(out) != 0 {
				t.Errorf("not refused as usage: exit %d, stderr %q, %d B of stdout", code, errOut, len(out))
			}
		})
	}
	t.Run("C6-c control: -circuit one passes the selector and stops at pk_missing", func(t *testing.T) {
		out, errOut, code := run("-circuit", "one")
		if code != errorCodes["pk_missing"] || string(errOut) != "agc_prover: error: pk_missing\n" || len(out) != 0 {
			t.Errorf("the control did not reach pk_missing: exit %d, stderr %q, %d B of stdout", code, errOut, len(out))
		}
	})
}
