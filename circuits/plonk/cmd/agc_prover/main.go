// agc_prover: the wallet's pinned PLONK prover (Story 14.6, Epic 14, D-233, D-234). `[CANDIDATE]`: nothing here is audited and nothing clears I-9.
//
//	agc_prover -circuit one|two -pk FILE -vk FILE -pk-sha256 HEX -vk-sha256 HEX      witness (JSON) on STDIN, the proof on STDOUT
//
// THE CIRCUIT SELECTOR (Story 14.7): `-circuit` is REQUIRED and is exactly `one` (the 10-input, one-note circuit of circuits/plonk/payment) or `two` (the 13-input,
// two-note circuit of circuits/plonk/payment2). It is never inferred from the witness, from the key or from a default: the wallet names the circuit it chose, the
// keys must be that circuit's (`key_wrong_circuit`), and the witness is parsed in that circuit's format only (`witness_malformed` otherwise).
//
// THE TRANSPORT (the start gate's item 2, Story 14.6):
//
//   - The witness, which holds the spending key, arrives ONLY on stdin, as one JSON object in the vector format of circuits/plonk/payment
//     (`payment.Witness`), read to end of input (at most 1 MiB). It is never an argument, never an environment variable, never a file, and
//     nothing is logged: gnark's logger is silenced, core dumps are switched off, and every failure is one fixed ERROR NAME on stderr.
//   - The witness has ONE text for each number (Story 18.22, D-915 Q2, DW-2235): before it is decoded, `scanWitness` walks its tokens and refuses, as
//     `witness_malformed`, anything but one object whose keys are each spelled exactly as one json tag of the circuit's `Witness` and used once, whose values
//     are strings (or, for a path, an array of strings), and in which every number is `0x` followed by exactly 64 lower-case hex digits or decimal with no
//     leading zero (`0|[1-9][0-9]*`, at most 78 digits), below p, the BN254 scalar modulus. So no sign, no `_`, no upper-case or short hex, no `0X`, `0b`
//     or `0o`, no octal leading `0`, no value at or above p (which gnark would read as its residue) and no repeated key (encoding/json keeps the last, and
//     matches a key to a field in any case). The four byte strings (`cipher0`, `tag0`, `cipher1`, `tag1`) are not numbers: `bytesOf` checks them.
//   - The reply is binary on stdout: u32 LE proof length, the proof (512 B: gnark's 520 B serialisation without its two slice counts), u32 LE
//     public-input count, then that many 32-byte big-endian public inputs. Nothing else is ever written to stdout.
//   - On failure stdout is empty, stderr holds exactly one line `agc_prover: error: <name>`, and the exit status is the name's code (see
//     errorCodes). No error text of gnark, strconv or encoding/json is ever printed: those include the offending value.
//
// THE KEYS (item 3): -pk and -vk name the proving and verifying key files. Each is read ONCE, hashed, compared with the sha256 the caller passes
// (the wallet's pin), and parsed from the same bytes, so a file swapped between the wallet's check and this read is refused here too. The
// proving key must carry exactly the verifying key given (`pk_vk_mismatch`) and the shape of the payment circuit (`key_wrong_circuit`).
//
// The circuit is compiled in this process from circuits/plonk/payment, so the binary's hash pins the circuit; Go computes no consensus
// arithmetic: every value arrives in the witness from Rust.
package main

import (
	"bytes"
	"crypto/rand"
	"crypto/sha256"
	"encoding/binary"
	"encoding/hex"
	"encoding/json"
	"flag"
	"fmt"
	"io"
	"math/big"
	"os"
	"reflect"
	"runtime/debug"
	"strings"
	"sync/atomic"
	"syscall"

	"github.com/consensys/gnark-crypto/ecc"
	"github.com/consensys/gnark-crypto/ecc/bn254/fr"
	"github.com/consensys/gnark/backend"
	"github.com/consensys/gnark/backend/plonk"
	plonkbn "github.com/consensys/gnark/backend/plonk/bn254"
	"github.com/consensys/gnark/backend/witness"
	"github.com/consensys/gnark/constraint"
	"github.com/consensys/gnark/frontend"
	"github.com/consensys/gnark/logger"
	"github.com/rs/zerolog"

	"agc.local/plonk/payment"
	"agc.local/plonk/payment2"
)

const (
	proofLen   = 512
	nativeLen  = 520
	pointsEnd  = 256
	maxWitness = 1 << 20
)

// errorCodes: the name is what the wallet reads, the code is the exit status. A name never carries a value.
var errorCodes = map[string]int{
	"usage":               2,
	"pk_missing":          10,
	"vk_missing":          11,
	"pk_hash_mismatch":    12,
	"vk_hash_mismatch":    13,
	"pk_unreadable":       14,
	"vk_unreadable":       15,
	"pk_vk_mismatch":      16,
	"key_wrong_circuit":   17,
	"circuit_compile":     18,
	"entropy_failed":      19,
	"witness_unreadable":  20,
	"witness_too_large":   21,
	"witness_malformed":   22,
	"witness_unsatisfied": 23,
	"prove_failed":        24,
	"proof_encoding":      25,
	"internal":            30,
}

// spec is what differs between the two circuits: how to compile it, how many public inputs it has, and how its witness is read. The set is closed.
type spec struct {
	compile func() (constraint.ConstraintSystem, error)
	public  int
	parse   func(w []byte) (frontend.Circuit, bool)
}

var circuits = map[string]spec{
	"one": {payment.Compile, payment.PublicInputs, func(raw []byte) (frontend.Circuit, bool) {
		var w payment.Witness
		if !decodeOne(raw, &w) {
			return nil, false
		}
		return w.Assignment(), true
	}},
	"two": {payment2.Compile, payment2.PublicInputs, func(raw []byte) (frontend.Circuit, bool) {
		var w payment2.Witness
		if !decodeOne(raw, &w) {
			return nil, false
		}
		return w.Assignment(), true
	}},
}

func fail(name string) {
	code, ok := errorCodes[name]
	if !ok {
		name, code = "internal", errorCodes["internal"]
	}
	fmt.Fprintf(os.Stderr, "agc_prover: error: %s\n", name)
	os.Exit(code)
}

func main() {
	// A crash must not leave a core file holding the witness, and a runtime panic must not print a value.
	_ = syscall.Setrlimit(syscall.RLIMIT_CORE, &syscall.Rlimit{Cur: 0, Max: 0})
	debug.SetTraceback("none")
	logger.Set(zerolog.Nop())
	defer func() {
		if recover() != nil {
			fail("internal")
		}
	}()
	run()
}

func sha(b []byte) string { s := sha256.Sum256(b); return hex.EncodeToString(s[:]) }

func run() {
	fs := flag.NewFlagSet("agc_prover", flag.ContinueOnError)
	fs.SetOutput(io.Discard)
	pkPath := fs.String("pk", "", "")
	vkPath := fs.String("vk", "", "")
	pkSum := fs.String("pk-sha256", "", "")
	vkSum := fs.String("vk-sha256", "", "")
	circuitName := fs.String("circuit", "", "")
	if fs.Parse(os.Args[1:]) != nil || fs.NArg() != 0 || *pkPath == "" || *vkPath == "" || !isHex64(*pkSum) || !isHex64(*vkSum) {
		fail("usage")
	}
	sp, known := circuits[*circuitName]
	if !known {
		fail("usage")
	}
	pkBytes, err := os.ReadFile(*pkPath)
	if err != nil {
		fail("pk_missing")
	}
	vkBytes, err := os.ReadFile(*vkPath)
	if err != nil {
		fail("vk_missing")
	}
	if !strings.EqualFold(sha(pkBytes), *pkSum) {
		fail("pk_hash_mismatch")
	}
	if !strings.EqualFold(sha(vkBytes), *vkSum) {
		fail("vk_hash_mismatch")
	}
	pk := plonk.NewProvingKey(ecc.BN254)
	if _, err := pk.ReadFrom(bytes.NewReader(pkBytes)); err != nil {
		fail("pk_unreadable")
	}
	vk := plonk.NewVerifyingKey(ecc.BN254)
	if _, err := vk.ReadFrom(bytes.NewReader(vkBytes)); err != nil {
		fail("vk_unreadable")
	}
	// The proving key embeds the verifying key it was made with; the two files must agree, byte for byte.
	embedded, ok := pk.VerifyingKey().(*plonkbn.VerifyingKey)
	if !ok {
		fail("pk_unreadable")
	}
	var eb bytes.Buffer
	if _, err := embedded.WriteTo(&eb); err != nil || !bytes.Equal(eb.Bytes(), vkBytes) {
		fail("pk_vk_mismatch")
	}
	ccs, err := sp.compile()
	if err != nil {
		fail("circuit_compile")
	}
	// The shape of THIS circuit: its public inputs (10 or 13), no commitments, and the domain the constraint system needs.
	if !keyShapeOK(embedded, ccs.GetNbConstraints()+ccs.GetNbPublicVariables(), sp.public) {
		fail("key_wrong_circuit")
	}

	raw, err := io.ReadAll(io.LimitReader(os.Stdin, maxWitness+1))
	if err != nil {
		fail("witness_unreadable")
	}
	if len(raw) > maxWitness {
		fail("witness_too_large")
	}
	assignment, ok := parseWitness(raw, sp)
	if !ok {
		fail("witness_malformed")
	}
	full, err := frontend.NewWitness(assignment, ecc.BN254.ScalarField())
	if err != nil {
		fail("witness_malformed")
	}
	if ccs.IsSolved(full) != nil {
		fail("witness_unsatisfied")
	}
	pub, err := full.Public()
	if err != nil {
		fail("witness_malformed")
	}
	reply, refusal := proveReply(ccs, pk, full, pub, sp.public)
	if refusal != "" {
		fail(refusal)
	}
	if _, err := os.Stdout.Write(reply); err != nil {
		fail("internal")
	}
}

// proveReply is the prove step: it returns the framed reply, or an empty reply and the name of the refusal. It writes nothing; the caller fails with the name
// BEFORE any byte of the reply reaches stdout.
func proveReply(ccs constraint.ConstraintSystem, pk plonk.ProvingKey, full, pub witness.Witness, public int) ([]byte, string) {
	// DW-825: gnark draws its blinding scalars from crypto/rand.Reader and drops the error of two of those draws (the scalar stays zero: a proof without
	// blinding, valid but not zero-knowledge). Every read in the prove step goes through the guard, and one failed read refuses the whole step.
	guard := &entropyGuard{r: rand.Reader}
	rand.Reader = guard
	// Story 16.2 (the room, decision 4): the STATISTICAL zero-knowledge mode, which blinds the quotient polynomial's shards as well (gnark's default blinds the
	// witness polynomials only). It changes no byte of the 512 B proof and no key; it costs prover memory and time (measured in Story 16.2's record).
	proof, err := plonk.Prove(ccs, pk, full, backend.WithStatisticalZeroKnowledge())
	rand.Reader = guard.r
	if guard.failed.Load() {
		return nil, "entropy_failed"
	}
	if err != nil {
		return nil, "prove_failed"
	}
	var pb bytes.Buffer
	if _, err := proof.WriteTo(&pb); err != nil {
		return nil, "proof_encoding"
	}
	p512, err := unframe(pb.Bytes())
	if err != nil {
		return nil, "proof_encoding"
	}
	vec, ok := pub.Vector().(fr.Vector)
	if !ok || len(vec) != public {
		return nil, "proof_encoding"
	}
	var out bytes.Buffer
	_ = binary.Write(&out, binary.LittleEndian, uint32(len(p512)))
	out.Write(p512)
	_ = binary.Write(&out, binary.LittleEndian, uint32(len(vec)))
	for i := range vec {
		b := vec[i].Bytes()
		out.Write(b[:])
	}
	return out.Bytes(), ""
}

// entropyGuard wraps a reader and remembers that any read of it failed (a flag, because gnark reads from several goroutines and ignores some errors; the
// error is still passed on, so gnark's own checks see it too).
type entropyGuard struct {
	r      io.Reader
	failed atomic.Bool
}

func (g *entropyGuard) Read(p []byte) (int, error) {
	n, err := g.r.Read(p)
	if err != nil {
		g.failed.Store(true)
	}
	return n, err
}

// isHex64 is true for exactly 64 hexadecimal digits (a sha256 given on the command line).
func isHex64(s string) bool {
	if len(s) != 64 {
		return false
	}
	_, err := hex.DecodeString(s)
	return err == nil
}

// keyShapeOK: the key has the chosen circuit's shape: its number of public inputs, no commitments, and the domain the constraint system (size = constraints +
// public inputs) needs.
func keyShapeOK(vk *plonkbn.VerifyingKey, size, public int) bool {
	domain := 1
	for domain < size {
		domain <<= 1
	}
	return vk.NbPublicVariables == uint64(public) && uint64(domain) == vk.Size && len(vk.Qcp) == 0
}

// parseWitness reads exactly one JSON object (unknown fields refused, nothing after it, not even whitespace-separated tokens or a stray brace) and
// builds the assignment. payment.Witness's own parsers panic with the offending value in the message; the recover turns that into ok=false and the value
// is never seen.
func parseWitness(raw []byte, sp spec) (c frontend.Circuit, ok bool) {
	defer func() {
		if recover() != nil {
			c, ok = nil, false
		}
	}()
	return sp.parse(raw)
}

// decodeOne reads exactly one JSON object into w (a pointer to a circuit's Witness): first the pre-scan of the raw bytes against w's own json tags (one
// text for each number, no repeated key: scanWitness), then the decode (unknown fields refused, nothing after it).
func decodeOne(raw []byte, w any) bool {
	t := reflect.TypeOf(w)
	if t == nil || t.Kind() != reflect.Pointer {
		return false
	}
	keys, ok := witnessKeys(t.Elem())
	if !ok || !scanWitness(raw, keys) {
		return false
	}
	dec := json.NewDecoder(bytes.NewReader(raw))
	dec.DisallowUnknownFields()
	if dec.Decode(w) != nil {
		return false
	}
	var rest json.RawMessage
	return dec.Decode(&rest) == io.EOF // anything at all after the object: a second value, a stray token, garbage
}

// keyKind is what one key of a witness holds.
type keyKind int

const (
	numberKey     keyKind = iota + 1 // one number, as a string
	numberListKey                    // a path: an array of numbers, each a string
	byteStringKey                    // a hex byte string, read by bytesOf (not a number)
)

// byteStringFields is the closed list of a Witness's byte strings, the fields the circuits' Assignment reads with bytesOf. Every other string field is a
// number, so a field added to a Witness later is held to the number forms by default (the strict side).
var byteStringFields = map[string]bool{"cipher0": true, "tag0": true, "cipher1": true, "tag1": true}

// witnessKeys reads the keys of a Witness struct from its json tags (never typed twice): a string field is a number unless it is one of byteStringFields,
// a []string field is a path. Any other field type, or a struct with no field, is not a witness format (ok=false).
func witnessKeys(t reflect.Type) (map[string]keyKind, bool) {
	if t.Kind() != reflect.Struct || t.NumField() == 0 {
		return nil, false
	}
	keys := make(map[string]keyKind, t.NumField())
	for i := 0; i < t.NumField(); i++ {
		f := t.Field(i)
		name, _, _ := strings.Cut(f.Tag.Get("json"), ",")
		if name == "" || name == "-" || !f.IsExported() {
			return nil, false
		}
		if _, dup := keys[name]; dup {
			return nil, false // two fields with one tag
		}
		switch {
		case f.Type.Kind() == reflect.String && byteStringFields[name]:
			keys[name] = byteStringKey
		case f.Type.Kind() == reflect.String:
			keys[name] = numberKey
		case f.Type.Kind() == reflect.Slice && f.Type.Elem().Kind() == reflect.String && !byteStringFields[name]:
			keys[name] = numberListKey
		default:
			return nil, false
		}
	}
	return keys, true
}

// modulus is p, the BN254 scalar field's modulus: a number of the witness must be below it.
var modulus = fr.Modulus()

// maxDecimalDigits bounds a decimal number before it is parsed: 2^256 has 78 digits, so no number below p is longer.
const maxDecimalDigits = 78

// canonicalNumber is true for exactly the two texts of a number (D-915 Q2): `0x` and 64 lower-case hex digits, or decimal with no leading zero (`0` or
// `[1-9][0-9]*`, at most 78 digits); and the value is below p. The length is checked before anything is parsed, so a long string costs nothing.
func canonicalNumber(s string) bool {
	v := new(big.Int)
	switch {
	case len(s) == 66 && s[0] == '0' && s[1] == 'x':
		for i := 2; i < len(s); i++ {
			if c := s[i]; !('0' <= c && c <= '9' || 'a' <= c && c <= 'f') {
				return false
			}
		}
		if _, ok := v.SetString(s[2:], 16); !ok {
			return false
		}
	case len(s) >= 1 && len(s) <= maxDecimalDigits:
		if s[0] == '0' && len(s) > 1 {
			return false // a leading zero (base 0 would read it as octal)
		}
		for i := 0; i < len(s); i++ {
			if c := s[i]; c < '0' || c > '9' {
				return false
			}
		}
		if _, ok := v.SetString(s, 10); !ok {
			return false
		}
	default:
		return false
	}
	return v.Cmp(modulus) < 0
}

// scanWitness is the pre-scan of the raw witness (Story 18.22): exactly one JSON object; every key a string spelled exactly as one of keys and used once (a
// key in another case is not a key: encoding/json would match it to a field and keep the last value); every value a string, or an array of strings for a
// path; every number held to canonicalNumber; nothing after the object. A number, a boolean, a null or a nested object or array where it does not belong is
// refused. A pure function of its arguments: it prints nothing and keeps no value.
func scanWitness(raw []byte, keys map[string]keyKind) bool {
	dec := json.NewDecoder(bytes.NewReader(raw))
	dec.UseNumber()
	if tok, err := dec.Token(); err != nil || tok != json.Delim('{') {
		return false
	}
	seen := make(map[string]bool, len(keys))
	for dec.More() {
		tok, err := dec.Token()
		if err != nil {
			return false
		}
		key, isString := tok.(string)
		if !isString || seen[key] {
			return false
		}
		kind, known := keys[key]
		if !known {
			return false
		}
		seen[key] = true
		tok, err = dec.Token()
		if err != nil {
			return false
		}
		switch kind {
		case numberKey:
			if s, isString := tok.(string); !isString || !canonicalNumber(s) {
				return false
			}
		case byteStringKey:
			if _, isString := tok.(string); !isString {
				return false
			}
		case numberListKey:
			if tok != json.Delim('[') {
				return false
			}
			for dec.More() {
				tok, err := dec.Token()
				if err != nil {
					return false
				}
				if s, isString := tok.(string); !isString || !canonicalNumber(s) {
					return false
				}
			}
			if tok, err := dec.Token(); err != nil || tok != json.Delim(']') {
				return false
			}
		default:
			return false
		}
	}
	if tok, err := dec.Token(); err != nil || tok != json.Delim('}') {
		return false
	}
	_, err := dec.Token()
	return err == io.EOF // anything at all after the object
}

// unframe turns gnark's 520 B serialisation into the 512 B form: the slice counts must be exactly 6 (claimed values) and 0 (commitments).
func unframe(n []byte) ([]byte, error) {
	if len(n) != nativeLen {
		return nil, fmt.Errorf("length")
	}
	if binary.BigEndian.Uint32(n[pointsEnd:pointsEnd+4]) != 6 || binary.BigEndian.Uint32(n[nativeLen-4:]) != 0 {
		return nil, fmt.Errorf("counts")
	}
	var b bytes.Buffer
	b.Write(n[:pointsEnd])
	b.Write(n[pointsEnd+4 : nativeLen-4])
	return b.Bytes(), nil
}
