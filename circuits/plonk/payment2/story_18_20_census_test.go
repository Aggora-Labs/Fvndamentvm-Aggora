package payment2

import (
	"bytes"
	"encoding/json"
	"os"
	"path/filepath"
	"reflect"
	"regexp"
	"sort"
	"strings"
	"testing"
)

// Story 18.20 criterion 1 (D-831): the census of assertions, the Go side of `mutants_v2.py --check-census`. Every line of the circuit's
// sources that calls an assertion carries a `// why:` tag, every tag has its row in ../testdata/assertions.json, every row finds its line, and
// what a row says must go red exists: its cases in the vector file with "expect": "refuse", its tests in this package. Whether the row's
// MUTANT exists and is required to be killed by that case is the runner's half (mutants2_v2.py), and the mutation run is the proof. This is
// the two-input circuit's copy of ../payment's test (a test file cannot be shared between packages): its sources are this package's and the
// one-input package's shared files (spend.go, klookup.go, ...), not that package's circuit.go. Evidence about the tests (I-9). `[CANDIDATE]`.

const censusTablePath = "../testdata/assertions.json"

// censusCalls is what makes a line an assertion: gnark's assertions, the decomposition that is the module's range check, and the two helpers
// whose whole body is assertions. The table carries the same list, and mutants_v2.py's ASSERTION_CALLS and ../payment's copy; all must agree.
var (
	censusCalls  = []string{"AssertIsEqual", "AssertIsDifferent", "AssertIsBoolean", "AssertIsCrumb", "AssertIsLessOrEqual", "ToBinary", "bits", "Bits", "KLookup", "owedHolds"}
	censusCallRE = regexp.MustCompile(`\b(?:` + strings.Join(censusCalls, "|") + `)\(`)
	censusTagRE  = regexp.MustCompile(`//\s*why:(\w+)`)
	censusTestRE = regexp.MustCompile(`(?m)^func (Test\w+)\(\w+ \*testing\.T\)`)
)

type censusRow struct {
	File         string   `json:"file"`
	Anchor       string   `json:"anchor"`
	Line         int      `json:"line"`
	Tag          string   `json:"tag"`
	Mutant       string   `json:"mutant"`
	Cases        []string `json:"cases"`
	Tests        []string `json:"tests"`
	Isolates     string   `json:"isolates"`
	NotSeparable string   `json:"not_separable"`
}

type censusCircuit struct {
	Rows []censusRow `json:"rows"`
}

type censusTable struct {
	About string        `json:"about"`
	Calls []string      `json:"assertion_calls"`
	One   censusCircuit `json:"one"`
	Two   censusCircuit `json:"two"`
}

type censusLine struct {
	file, text, tag string
	line            int
	call            bool
}

// censusRead reads the table; a missing or malformed table FAILS, naming the file (R5).
func censusRead(t *testing.T) *censusTable {
	t.Helper()
	b, err := os.ReadFile(censusTablePath)
	if err != nil {
		t.Fatalf("the census table %s cannot be read (Story 18.20 criterion 1; it is committed beside cases.json): %v", censusTablePath, err)
	}
	dec := json.NewDecoder(bytes.NewReader(b))
	dec.DisallowUnknownFields()
	var tab censusTable
	if err := dec.Decode(&tab); err != nil {
		t.Fatalf("the census table %s is malformed: %v", censusTablePath, err)
	}
	return &tab
}

// censusSources lists every line of the census's sources: the non-test Go files of dirs (relative to circuits/plonk), less except.
func censusSources(t *testing.T, dirs []string, except map[string]bool) []censusLine {
	t.Helper()
	var out []censusLine
	for _, d := range dirs {
		paths, err := filepath.Glob(filepath.Join("..", d, "*.go"))
		if err != nil {
			t.Fatal(err)
		}
		sort.Strings(paths)
		for _, p := range paths {
			rel := d + "/" + filepath.Base(p)
			if strings.HasSuffix(p, "_test.go") || except[rel] {
				continue
			}
			b, err := os.ReadFile(p)
			if err != nil {
				t.Fatal(err)
			}
			for i, text := range strings.Split(string(b), "\n") {
				code := text
				if j := strings.Index(code, "//"); j >= 0 {
					code = code[:j]
				}
				l := censusLine{file: rel, line: i + 1, text: text}
				if m := censusTagRE.FindStringSubmatch(text); m != nil {
					l.tag = m[1]
				}
				l.call = censusCallRE.MatchString(code) && !strings.HasPrefix(strings.TrimSpace(code), "func ")
				out = append(out, l)
			}
		}
	}
	if len(out) == 0 {
		t.Fatalf("no source line found under %v: the census reads nothing", dirs)
	}
	return out
}

// censusTestNames lists the top-level tests of this package's _test.go files.
func censusTestNames(t *testing.T) map[string]bool {
	t.Helper()
	paths, err := filepath.Glob("*_test.go")
	if err != nil {
		t.Fatal(err)
	}
	names := map[string]bool{}
	for _, p := range paths {
		b, err := os.ReadFile(p)
		if err != nil {
			t.Fatal(err)
		}
		for _, m := range censusTestRE.FindAllStringSubmatch(string(b), -1) {
			names[m[1]] = true
		}
	}
	return names
}

// censusCheck makes every check of the census for one circuit; expect maps each vector case to its verdict.
func censusCheck(t *testing.T, tab *censusTable, rows []censusRow, lines []censusLine, expect map[string]string, tests map[string]bool) {
	t.Helper()
	if !reflect.DeepEqual(tab.Calls, censusCalls) {
		t.Errorf("the table's assertion_calls %v differ from this test's %v", tab.Calls, censusCalls)
	}
	if len(rows) == 0 {
		t.Fatalf("%s has no rows for this circuit", censusTablePath)
	}
	byFile := map[string][]int{}
	tagged := 0
	for i, l := range lines {
		byFile[l.file] = append(byFile[l.file], i)
		if l.call && l.tag == "" {
			t.Errorf("%s:%d: an assertion call without a `// why:` tag: %s", l.file, l.line, strings.TrimSpace(l.text))
		}
		if l.tag != "" {
			tagged++
			if !l.call {
				t.Errorf("%s:%d: a `// why:%s` tag on a line that holds no assertion call", l.file, l.line, l.tag)
			}
		}
	}
	claimed := map[int]int{}
	for _, r := range rows {
		where := r.File + " `" + r.Anchor + "`"
		var hits []int
		for _, i := range byFile[r.File] {
			if r.Anchor != "" && strings.Contains(lines[i].text, r.Anchor) {
				hits = append(hits, i)
			}
		}
		if len(hits) != 1 {
			t.Errorf("the row of %s finds %d lines of the census's sources, not one", where, len(hits))
		} else {
			claimed[hits[0]]++
			if l := lines[hits[0]]; l.tag != r.Tag {
				t.Errorf("the row of %s has the tag %q; the line (%s:%d) has %q", where, r.Tag, l.file, l.line, l.tag)
			}
		}
		if r.Mutant == "" {
			t.Errorf("the row of %s names no mutant", where)
		}
		for _, c := range r.Cases {
			if e, ok := expect[c]; !ok {
				t.Errorf("the row of %s: the vector file has no case %q", where, c)
			} else if e != "refuse" {
				t.Errorf("the row of %s: the case %q is %q, not \"refuse\"", where, c, e)
			}
		}
		for _, name := range r.Tests {
			if !tests[name] {
				t.Errorf("the row of %s: this package's tests have no %s", where, name)
			}
		}
		if r.NotSeparable == "" && len(r.Cases) == 0 && len(r.Tests) == 0 {
			t.Errorf("the row of %s names no case and no test that its mutant turns red, and does not say it is not separable", where)
		}
	}
	for i, l := range lines {
		if l.tag == "" {
			continue
		}
		switch claimed[i] {
		case 0:
			t.Errorf("%s:%d: `// why:%s` has no row in %s", l.file, l.line, l.tag, censusTablePath)
		case 1:
		default:
			t.Errorf("%s:%d: %d rows claim the line", l.file, l.line, claimed[i])
		}
	}
	t.Logf("%d tagged assertion lines, %d rows", tagged, len(rows))
}

// TestStory1820TheAssertionCensus: the two-input circuit (this package's sources and ../payment's, its circuit.go excepted) against the
// table's "two" rows.
func TestStory1820TheAssertionCensus(t *testing.T) {
	tab := censusRead(t)
	v, err := LoadVectors(vectorsPath)
	if err != nil {
		t.Fatalf("the vector file %s: %v", vectorsPath, err)
	}
	expect := map[string]string{}
	for _, c := range v.Cases {
		expect[c.Name] = c.Expect
	}
	censusCheck(t, tab, tab.Two.Rows, censusSources(t, []string{"payment2", "payment"}, map[string]bool{"payment/circuit.go": true}), expect, censusTestNames(t))
}
