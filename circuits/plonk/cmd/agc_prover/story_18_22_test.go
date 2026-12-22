package main

// Story 18.22 (D-915 Q2, DW-2235) `[CANDIDATE]`: agc_prover's witness reader takes ONE text for each number and refuses a repeated key. The rule: every number
// of the witness is `0x` and exactly 64 lower-case hex digits, or decimal with no leading zero (`0|[1-9][0-9]*`), and below p (the BN254 scalar modulus); a
// key is spelled exactly as one json tag of the circuit's Witness and used once. Everything else is `witness_malformed` (exit 22), refused by the pre-scan
// `scanWitness` before the decode. Nothing here shows a circuit sound (I-9).

import (
	"bytes"
	"encoding/binary"
	"encoding/json"
	"go/ast"
	"go/parser"
	"go/token"
	"math/big"
	"os"
	"reflect"
	"regexp"
	"sort"
	"strings"
	"testing"

	"github.com/consensys/gnark-crypto/ecc"
	"github.com/consensys/gnark-crypto/ecc/bn254/fr"
	"github.com/consensys/gnark/frontend"

	"agc.local/plonk/payment"
	"agc.local/plonk/payment2"
)

// The committed vector files and the count of cases each held when Story 18.22 was written (R2: a run below it FAILS; R4: never lowered).
const (
	story1822CasesOne    = "../../testdata/cases.json"
	story1822CasesTwo    = "../../testdata/cases2.json"
	story1822MinCasesOne = 141
	story1822MinCasesTwo = 165
)

// story1822Circuit is one circuit as the tests here see it: its name in `circuits`, its Witness type, its assign.go, its vectors, and the key of one of its
// path fields.
type story1822Circuit struct {
	name, assign, vectors, path string
	witness                     reflect.Type
}

var story1822Circuits = []story1822Circuit{
	{"one", "../../payment/assign.go", story1822CasesOne, "path", reflect.TypeOf(payment.Witness{})},
	{"two", "../../payment2/assign.go", story1822CasesTwo, "path_a", reflect.TypeOf(payment2.Witness{})},
}

// story1822ReplaceOne replaces the one match of re in raw with repl, and fails unless there is exactly one match (so a row changes the one value it names).
func story1822ReplaceOne(t *testing.T, raw []byte, re *regexp.Regexp, repl string) []byte {
	t.Helper()
	locs := re.FindAllIndex(raw, -1)
	if len(locs) != 1 {
		t.Fatalf("%s matches %d times in the witness, not once", re, len(locs))
	}
	out := append([]byte{}, raw[:locs[0][0]]...)
	out = append(out, repl...)
	return append(out, raw[locs[0][1]:]...)
}

// story1822Value is the witness with the value of `key` (a number field) replaced by the JSON text `text` (a quoted string, or anything else).
func story1822Value(t *testing.T, raw []byte, key, text string) []byte {
	t.Helper()
	return story1822ReplaceOne(t, raw, regexp.MustCompile(`"`+regexp.QuoteMeta(key)+`":"[^"]*"`), `"`+key+`":`+text)
}

// story1822PathElement is the witness with the FIRST element of the path field `key` replaced by the JSON text `text`.
func story1822PathElement(t *testing.T, raw []byte, key, text string) []byte {
	t.Helper()
	return story1822ReplaceOne(t, raw, regexp.MustCompile(`"`+regexp.QuoteMeta(key)+`":\["[^"]*"`), `"`+key+`":[`+text)
}

func story1822Quote(s string) string {
	b, err := json.Marshal(s)
	if err != nil {
		panic("a Go string always marshals")
	}
	return string(b)
}

// story1822BytesOfFields reads assign.go and returns the json tags of the Witness fields that its code passes to `bytesOf` (`bytesOf(w.X, n)`): the byte
// strings by the parser's own code, not by a list typed here.
func story1822BytesOfFields(t *testing.T, assign string, wt reflect.Type) []string {
	t.Helper()
	f, err := parser.ParseFile(token.NewFileSet(), assign, nil, 0)
	if err != nil {
		t.Fatalf("%s: %v", assign, err)
	}
	set := map[string]bool{}
	ast.Inspect(f, func(n ast.Node) bool {
		call, ok := n.(*ast.CallExpr)
		if !ok || len(call.Args) == 0 {
			return true
		}
		if id, ok := call.Fun.(*ast.Ident); !ok || id.Name != "bytesOf" {
			return true
		}
		sel, ok := call.Args[0].(*ast.SelectorExpr)
		if !ok {
			t.Errorf("%s: bytesOf is called on something other than a field of the witness", assign)
			return true
		}
		field, ok := wt.FieldByName(sel.Sel.Name)
		if !ok {
			t.Errorf("%s: bytesOf reads %s, which is not a field of %s", assign, sel.Sel.Name, wt)
			return true
		}
		name, _, _ := strings.Cut(field.Tag.Get("json"), ",")
		set[name] = true
		return true
	})
	var out []string
	for k := range set {
		out = append(out, k)
	}
	sort.Strings(out)
	return out
}

// TestStory1822TheReaderTakesOneTextForEachNumber: the table of forms over both circuits, in process (each refusal shown to be the pre-scan's: the same bytes
// with the one offending value replaced by `1` pass it and are read), and the families of refusal on the shipped one-input binary.
func TestStory1822TheReaderTakesOneTextForEachNumber(t *testing.T) {
	p := fr.Modulus()
	pMinus1 := new(big.Int).Sub(p, big.NewInt(1))
	hex64 := func(v *big.Int) string { return "0x" + leftPad(v.Text(16), 64) }

	t.Run("the byte-string fields are exactly the fields assign.go reads with bytesOf, and every other field is a number", func(t *testing.T) {
		for _, c := range story1822Circuits {
			keys, ok := witnessKeys(c.witness)
			if !ok {
				t.Fatalf("%s: witnessKeys refused the circuit's own Witness", c.name)
			}
			if len(keys) != c.witness.NumField() {
				t.Errorf("%s: %d keys for %d fields", c.name, len(keys), c.witness.NumField())
			}
			var bytesKeys []string
			for k, kind := range keys {
				switch kind {
				case byteStringKey:
					bytesKeys = append(bytesKeys, k)
				case numberKey, numberListKey:
				default:
					t.Errorf("%s: key %q has no kind", c.name, k)
				}
			}
			sort.Strings(bytesKeys)
			if want := story1822BytesOfFields(t, c.assign, c.witness); !reflect.DeepEqual(bytesKeys, want) {
				t.Errorf("%s: the reader's byte strings are %v, assign.go reads %v with bytesOf", c.name, bytesKeys, want)
			}
			if keys[c.path] != numberListKey {
				t.Errorf("%s: %q is not read as a path of numbers", c.name, c.path)
			}
		}
	})

	accepted := []struct{ name, value string }{
		{"zero in decimal", "0"},
		{"zero as 0x and 64 zeros", "0x" + strings.Repeat("0", 64)},
		{"1000 in decimal", "1000"},
		{"2^64-1 in decimal", "18446744073709551615"},
		{"p-1 in decimal (the boundary below p)", pMinus1.String()},
		{"p-1 as 0x and 64 lower-case hex digits (the boundary below p)", hex64(pMinus1)},
	}
	refused := []struct{ name, text string }{
		{"a plus sign", story1822Quote("+5")},
		{"a minus sign", story1822Quote("-1")},
		{"minus zero", story1822Quote("-0")},
		{"an underscore between digits", story1822Quote("1_0")},
		{"an underscore in a thousands group", story1822Quote("1_000")},
		{"an upper-case 0X prefix", story1822Quote("0X" + strings.Repeat("0", 61) + "3e8")},
		{"upper-case hex digits", story1822Quote("0x" + strings.ToUpper(strings.TrimPrefix(hex64(pMinus1), "0x")))},
		{"a hex of 63 digits", story1822Quote("0x" + strings.Repeat("0", 60) + "3e8")},
		{"a hex of 65 digits", story1822Quote("0x" + strings.Repeat("0", 62) + "3e8")},
		{"a short hex", story1822Quote("0x3e8")},
		{"a 0b prefix", story1822Quote("0b101")},
		{"a 0o prefix", story1822Quote("0o17")},
		{"a leading zero (octal to base 0)", story1822Quote("010")},
		{"two zeros", story1822Quote("00")},
		{"a leading zero on 1000 written in octal", story1822Quote("01750")},
		{"p in decimal", story1822Quote(p.String())},
		{"p+1 in decimal", story1822Quote(new(big.Int).Add(p, big.NewInt(1)).String())},
		{"p as 0x and 64 hex digits", story1822Quote(hex64(p))},
		{"0x and 64 f (2^256-1)", story1822Quote("0x" + strings.Repeat("f", 64))},
		{"a decimal of 78 digits (inside the length cap, refused by the value: 10^77 is above p)", story1822Quote("1" + strings.Repeat("0", 77))},
		{"a decimal of 79 digits", story1822Quote("1" + strings.Repeat("0", 78))},
		{"an empty string", story1822Quote("")},
		{"a space before the digits", story1822Quote(" 1")},
		{"a number, not a string", "1000"},
		{"a null", "null"},
		{"a boolean", "true"},
		{"an object", `{"v":"1"}`},
		{"an array where a number is", `["1"]`},
	}

	for _, c := range story1822Circuits {
		honest := bytes.TrimSpace(caseWitness(t, c.vectors, "valid"))
		sp := circuits[c.name]
		if _, ok := parseWitness(honest, sp); !ok {
			t.Fatalf("%s: the valid case is refused", c.name)
		}
		for _, row := range accepted {
			t.Run(c.name+": accepted: "+row.name, func(t *testing.T) {
				for _, raw := range [][]byte{story1822Value(t, honest, "fee", story1822Quote(row.value)), story1822PathElement(t, honest, c.path, story1822Quote(row.value))} {
					if !scanWitness(raw, mustKeys(t, c.witness)) {
						t.Error("the pre-scan refused it")
					}
					if _, ok := parseWitness(raw, sp); !ok {
						t.Error("the reader refused it")
					}
				}
			})
		}
		for _, row := range refused {
			t.Run(c.name+": refused: "+row.name, func(t *testing.T) {
				for where, control := range map[string][]byte{
					"the fee":                  story1822Value(t, honest, "fee", story1822Quote("1")),
					"the path's first element": story1822PathElement(t, honest, c.path, story1822Quote("1")),
				} {
					if !scanWitness(control, mustKeys(t, c.witness)) {
						t.Fatalf("%s: the control (the offending value replaced by 1) is refused by the pre-scan", where)
					}
					if _, ok := parseWitness(control, sp); !ok {
						t.Fatalf("%s: the control (the offending value replaced by 1) is refused by the reader", where)
					}
				}
				for where, raw := range map[string][]byte{
					"the fee":                  story1822Value(t, honest, "fee", row.text),
					"the path's first element": story1822PathElement(t, honest, c.path, row.text),
				} {
					if scanWitness(raw, mustKeys(t, c.witness)) {
						t.Errorf("%s: the pre-scan accepted it", where)
					}
					if _, ok := parseWitness(raw, sp); ok {
						t.Errorf("%s: the reader accepted it", where)
					}
				}
			})
		}
		t.Run(c.name+": refused: a repeated path key", func(t *testing.T) {
			raw := story1822ReplaceOne(t, honest, regexp.MustCompile(`"`+c.path+`":\[`), `"`+c.path+`":[],"`+c.path+`":[`)
			if _, ok := parseWitness(raw, sp); ok {
				t.Error("a repeated path key was accepted")
			}
		})
		t.Run(c.name+": the valid case of the other circuit is not this circuit's", func(t *testing.T) {
			for _, o := range story1822Circuits {
				if o.name != c.name {
					if _, ok := parseWitness(bytes.TrimSpace(caseWitness(t, o.vectors, "valid")), sp); ok {
						t.Errorf("the %s valid case was read as a %s witness", o.name, c.name)
					}
				}
			}
		})
	}

	// The shipped binary: the honest witness proves with the public words the in-process path gives, and one row of each family is witness_malformed.
	t.Run("the shipped binary: the honest witness proves and its public words are the in-process reader's", func(t *testing.T) {
		run := story1820InstalledProverOne(t)
		honest := bytes.TrimSpace(validWitnessJSON(t))
		c, ok := parseWitness(honest, circuits["one"])
		if !ok {
			t.Fatal("the in-process reader refused the valid case")
		}
		full, err := frontend.NewWitness(c, ecc.BN254.ScalarField())
		if err != nil {
			t.Fatalf("frontend.NewWitness: %T", err)
		}
		pub, err := full.Public()
		if err != nil {
			t.Fatalf("Public: %T", err)
		}
		vec, ok := pub.Vector().(fr.Vector)
		if !ok || len(vec) != payment.PublicInputs {
			t.Fatal("the public vector is not 10 BN254 elements")
		}
		var want []byte
		for i := range vec {
			b := vec[i].Bytes()
			want = append(want, b[:]...)
		}
		out, errOut, code := run(honest)
		if code != 0 || len(errOut) != 0 || len(out) != 4+proofLen+4+32*payment.PublicInputs {
			t.Fatalf("the honest witness did not prove: exit %d, stderr %q, %d B of stdout", code, errOut, len(out))
		}
		if binary.LittleEndian.Uint32(out[:4]) != proofLen || binary.LittleEndian.Uint32(out[4+proofLen:]) != uint32(payment.PublicInputs) {
			t.Fatal("the reply is not framed as 512 B of proof and 10 public inputs")
		}
		if got := out[4+proofLen+4:]; !bytes.Equal(got, want) {
			t.Errorf("the reply's public words differ from the in-process reader's:\n got %x\nwant %x", got, want)
		}
	})
	for _, row := range []struct{ family, text string }{
		{"a sign", story1822Quote("+1000")},
		{"a leading zero", story1822Quote("01750")},
		{"a value at or above p", story1822Quote(new(big.Int).Add(p, big.NewInt(1000)).String())},
	} {
		t.Run("the shipped binary: "+row.family+" is witness_malformed", func(t *testing.T) {
			story1822Malformed(t, story1822Value(t, bytes.TrimSpace(validWitnessJSON(t)), "fee", row.text))
		})
	}
	t.Run("the shipped binary: a repeated key is witness_malformed", func(t *testing.T) {
		honest := bytes.TrimSpace(validWitnessJSON(t))
		story1822Malformed(t, append(append([]byte{}, honest[:len(honest)-1]...), []byte(`,"fee":"1000"}`)...)) // the same value twice
	})
}

// story1822Malformed: the shipped one-input binary refuses raw as witness_malformed (exit 22), one stderr line naming no value, nothing on stdout; the
// in-process reader refuses it too.
func story1822Malformed(t *testing.T, raw []byte) {
	t.Helper()
	if _, ok := parseWitness(raw, circuits["one"]); ok {
		t.Error("the in-process reader accepted it")
	}
	out, errOut, code := story1820InstalledProverOne(t)(raw)
	if code != errorCodes["witness_malformed"] || string(errOut) != "agc_prover: error: witness_malformed\n" || len(out) != 0 {
		t.Errorf("not refused as witness_malformed: exit %d, stderr %q, %d B of stdout", code, errOut, len(out))
	}
}

func mustKeys(t *testing.T, wt reflect.Type) map[string]keyKind {
	t.Helper()
	keys, ok := witnessKeys(wt)
	if !ok {
		t.Fatalf("witnessKeys refused %s", wt)
	}
	return keys
}

func leftPad(s string, n int) string {
	if len(s) >= n {
		return s
	}
	return strings.Repeat("0", n-len(s)) + s
}

// TestStory1822EveryCommittedHonestWitnessIsAccepted: every `w` of the committed vectors is read, whatever its expect: the honest cases (`accept`) and the
// attack cases (`refuse`), which the circuit refuses by CONSTRAINT and never by form, so the READER accepts each of them (listed by name in the log). A case
// refused here is a vector to read first, not a reason to loosen the reader.
func TestStory1822EveryCommittedHonestWitnessIsAccepted(t *testing.T) {
	for _, c := range story1822Circuits {
		b, err := os.ReadFile(c.vectors)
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
		minCases := map[string]int{"one": story1822MinCasesOne, "two": story1822MinCasesTwo}[c.name]
		if len(v.Cases) < minCases {
			t.Fatalf("%s: %d cases in %s, fewer than the %d Story 18.22 read", c.name, len(v.Cases), c.vectors, minCases)
		}
		keys := mustKeys(t, c.witness)
		var honest, attacks int
		var byConstraint []string
		for _, cs := range v.Cases {
			if !scanWitness(cs.W, keys) {
				t.Errorf("%s/%s (expect %s): refused by the pre-scan", c.name, cs.Name, cs.Expect)
				continue
			}
			if _, ok := parseWitness(cs.W, circuits[c.name]); !ok {
				t.Errorf("%s/%s (expect %s): refused by the reader", c.name, cs.Name, cs.Expect)
				continue
			}
			switch cs.Expect {
			case "accept":
				honest++
			case "refuse":
				attacks++
				byConstraint = append(byConstraint, cs.Name)
			default:
				t.Errorf("%s/%s: expect %q is neither accept nor refuse", c.name, cs.Name, cs.Expect)
			}
		}
		if honest == 0 {
			t.Errorf("%s: no honest case was read", c.name)
		}
		t.Logf("%s: %d honest cases and %d attack cases read; the attack cases, refused by constraint and accepted by the READER: %s", c.name, honest, attacks, strings.Join(byConstraint, ", "))
	}
}

// TestStory1822ARepeatedKeyInAnyCaseIsRefused: a key used twice (the honest value first or last), a key in another case (encoding/json would match `Fee` and
// `FEE` to `fee` and keep the last value; DisallowUnknownFields does not refuse them, as the control shows), a key with a trailing space and an unknown key are
// each refused by the pre-scan, on both circuits; and a repeated `nf_a` on the two-input circuit.
func TestStory1822ARepeatedKeyInAnyCaseIsRefused(t *testing.T) {
	for _, c := range story1822Circuits {
		honest := bytes.TrimSpace(caseWitness(t, c.vectors, "valid"))
		sp := circuits[c.name]
		keys := mustKeys(t, c.witness)
		var base map[string]any
		if err := json.Unmarshal(honest, &base); err != nil {
			t.Fatal(err)
		}
		fee, ok := base["fee"].(string)
		if !ok {
			t.Fatalf("%s: the valid case has no fee string", c.name)
		}
		head, tail := honest[:len(honest)-1], []byte("}")
		rows := []struct {
			name string
			raw  []byte
			// lenient is true where encoding/json with DisallowUnknownFields alone (the reader before Story 18.22) reads the bytes without error.
			lenient bool
		}{
			{"fee twice, a wrong value first and the honest one last", append([]byte(`{"fee":"1",`), honest[1:]...), true},
			{"fee twice, the honest value first and a wrong one last", append(append([]byte{}, head...), append([]byte(`,"fee":"1"`), tail...)...), true},
			{"fee twice, the same value", append(append([]byte{}, head...), append([]byte(`,"fee":`+story1822Quote(fee)), tail...)...), true},
			{"fee then Fee", append(append([]byte{}, head...), append([]byte(`,"Fee":"1"`), tail...)...), true},
			{"FEE alone, in place of fee", story1822ReplaceOne(t, honest, regexp.MustCompile(`"fee":`), `"FEE":`), true},
			{"a key with a trailing space", story1822ReplaceOne(t, honest, regexp.MustCompile(`"fee":`), `"fee ":`), false},
			{"an unknown key", append(append([]byte{}, head...), append([]byte(`,"nope":"1"`), tail...)...), false},
		}
		if c.name == "two" {
			rows = append(rows, struct {
				name    string
				raw     []byte
				lenient bool
			}{"nf_a twice", append(append([]byte{}, head...), append([]byte(`,"nf_a":"1"`), tail...)...), true})
		}
		for _, row := range rows {
			t.Run(c.name+": "+row.name, func(t *testing.T) {
				if row.lenient {
					w := reflect.New(c.witness).Interface()
					dec := json.NewDecoder(bytes.NewReader(row.raw))
					dec.DisallowUnknownFields()
					if err := dec.Decode(w); err != nil {
						t.Fatalf("encoding/json alone refused it (%T), so this row does not show the pre-scan's refusal", err)
					}
				}
				if scanWitness(row.raw, keys) {
					t.Error("the pre-scan accepted it")
				}
				if _, ok := parseWitness(row.raw, sp); ok {
					t.Error("the reader accepted it")
				}
			})
		}
	}
}
