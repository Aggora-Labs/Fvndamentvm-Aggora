package payment

// Story 17.26: the k lookup. Every root and path used here is Rust's (testdata/klookup.json, circuits/plonk/vectors `jsonk`), except the
// root recomputed from the committed k_table.bin, which is computed by the gadget's own hash roles as constraints: Go computes no hash natively.

import (
	"crypto/sha256"
	"encoding/binary"
	"encoding/hex"
	"encoding/json"
	"math/big"
	"os"
	"strings"
	"sync"
	"testing"

	"github.com/consensys/gnark-crypto/ecc"
	"github.com/consensys/gnark/constraint"
	"github.com/consensys/gnark/constraint/solver"
	"github.com/consensys/gnark/frontend"
	"github.com/consensys/gnark/frontend/cs/scs"
	"github.com/consensys/gnark/test"
	stdbits "github.com/consensys/gnark/std/math/bits"

	bn254cs "github.com/consensys/gnark/constraint/bn254"
)

const kLeaves = 1 << KTreeDepth

type kLookupCase struct {
	Age         string   `json:"age"`
	K           string   `json:"k"`
	Path        []string `json:"path"`
	AliasedRoot string   `json:"aliased_root"`
}

type kVectors struct {
	TableSha256 string        `json:"table_sha256"`
	Root        string        `json:"root"`
	Lookups     []kLookupCase `json:"lookups"`
	Wide        []kLookupCase `json:"wide"`
}

func loadK(t *testing.T) *kVectors {
	t.Helper()
	b, err := os.ReadFile("../testdata/klookup.json")
	if err != nil {
		t.Fatal(err)
	}
	var v kVectors
	if err := json.Unmarshal(b, &v); err != nil {
		t.Fatal(err)
	}
	if len(v.Lookups) < 9 || len(v.Wide) < 4 {
		t.Fatalf("klookup.json holds %d lookups and %d wide ages", len(v.Lookups), len(v.Wide))
	}
	return &v
}

func (v *kVectors) at(t *testing.T, age string) kLookupCase {
	t.Helper()
	for _, c := range v.Lookups {
		if c.Age == age {
			return c
		}
	}
	t.Fatalf("klookup.json has no age %s", age)
	return kLookupCase{}
}

// kTableFile reads the committed table and checks it against its committed pin.
func kTableFile(t *testing.T) []byte {
	t.Helper()
	b, err := os.ReadFile("../../../reference/phase1-math/k_table.bin")
	if err != nil {
		t.Fatal(err)
	}
	pin, err := os.ReadFile("../../../reference/phase1-math/k_table.bin.sha256")
	if err != nil {
		t.Fatal(err)
	}
	sum := sha256.Sum256(b)
	if f := strings.Fields(string(pin)); len(f) == 0 || f[0] != hex.EncodeToString(sum[:]) {
		t.Fatal("k_table.bin is not the file k_table.bin.sha256 pins")
	}
	if len(b) != 16*7910 {
		t.Fatalf("k_table.bin is %d bytes", len(b))
	}
	return b
}

// kEntry is entry i of the table's bytes (16 B little-endian), zero past the end.
func kEntry(table []byte, i int) *big.Int {
	if 16*(i+1) > len(table) {
		return new(big.Int)
	}
	lo, hi := binary.LittleEndian.Uint64(table[16*i:]), binary.LittleEndian.Uint64(table[16*i+8:])
	v := new(big.Int).Lsh(new(big.Int).SetUint64(hi), 64)
	return v.Or(v, new(big.Int).SetUint64(lo))
}

// kTreeProbe builds the WHOLE tree with the gadget's two roles: leaf i from (i, K[i]), the nodes pair by pair, left child first.
type kTreeProbe struct {
	K    []frontend.Variable
	Root frontend.Variable
}

func (c *kTreeProbe) Define(a frontend.API) error {
	level := make([]frontend.Variable, len(c.K))
	for i := range level {
		level[i] = hashKLeaf(a, i, c.K[i])
	}
	for len(level) > 1 {
		above := make([]frontend.Variable, len(level)/2)
		for i := range above {
			above[i] = hashKNode(a, level[2*i], level[2*i+1])
		}
		level = above
	}
	a.AssertIsEqual(level[0], c.Root)
	return nil
}

// kProbe is the gadget alone.
type kProbe struct {
	Age, K frontend.Variable
	Path   [KTreeDepth]frontend.Variable
}

func (c *kProbe) Define(a frontend.API) error {
	KLookup(a, c.Age, c.K, &c.Path)
	return nil
}

// kPathProbe is the gadget's walk with the root as a value, so a test can ask for a root other than the table's.
type kPathProbe struct {
	Age, K, Out frontend.Variable
	Path        [KTreeDepth]frontend.Variable
}

func (c *kPathProbe) Define(a frontend.API) error {
	a.AssertIsEqual(kRootFrom(a, c.Age, c.K, &c.Path), c.Out)
	return nil
}

// kWideProbe is the NEGATIVE CONTROL of the width test: the same walk with the age NOT bounded (a full-width decomposition).
type kWideProbe struct {
	Age, K, Out frontend.Variable
	Path        [KTreeDepth]frontend.Variable
}

func (c *kWideProbe) Define(a frontend.API) error {
	idx := a.ToBinary(c.Age)
	cur := hashKLeaf(a, c.Age, c.K)
	for i := 0; i < KTreeDepth; i++ {
		left := a.Select(idx[i], c.Path[i], cur)
		cur = hashKNode(a, left, a.Sub(a.Add(cur, c.Path[i]), left))
	}
	a.AssertIsEqual(cur, c.Out)
	return nil
}

func compileK(t *testing.T, c frontend.Circuit) constraint.ConstraintSystem {
	t.Helper()
	ccs, err := frontend.Compile(ecc.BN254.ScalarField(), scs.NewBuilder, c)
	if err != nil {
		t.Fatal(err)
	}
	if err := NoCommitments(ccs); err != nil {
		t.Fatal(err)
	}
	return ccs
}

var kCompiled struct {
	once sync.Once
	ccs  constraint.ConstraintSystem
}

func kGadget(t *testing.T) constraint.ConstraintSystem {
	t.Helper()
	kCompiled.once.Do(func() { kCompiled.ccs = compileK(t, &kProbe{}) })
	if kCompiled.ccs == nil {
		t.Fatal("the gadget did not compile")
	}
	return kCompiled.ccs
}

var kField = ecc.BN254.ScalarField()

func ksolves(t *testing.T, circuit, assignment frontend.Circuit) bool {
	t.Helper()
	return test.IsSolved(circuit, assignment, kField) == nil
}

func satisfies(t *testing.T, ccs constraint.ConstraintSystem, assignment frontend.Circuit, opts ...solver.Option) bool {
	t.Helper()
	w, err := frontend.NewWitness(assignment, ecc.BN254.ScalarField())
	if err != nil {
		t.Fatal(err)
	}
	return ccs.IsSolved(w, opts...) == nil
}

func kAssign(age, k *big.Int, path []string) *kProbe {
	a := &kProbe{Age: age, K: k}
	if len(path) != KTreeDepth {
		panic("a k path of the wrong length in a vector file")
	}
	for i, p := range path {
		a.Path[i] = num(p)
	}
	return a
}

func plus(v *big.Int, d int64) *big.Int {
	o := new(big.Int).Add(v, big.NewInt(d))
	return o.Mod(o, ecc.BN254.ScalarField())
}

// TestStory1726RootFromTheTableThroughTheGadget: the 8,192 leaves of the committed k_table.bin, hashed by the gadget's roles under gnark's
// test engine, reach the constant of kroot_gen.go, which is the root Rust wrote. One changed byte of a copy of the table does not.
func TestStory1726RootFromTheTableThroughTheGadget(t *testing.T) {
	v := loadK(t)
	table := kTableFile(t)
	if num(v.Root).Cmp(hexInt(kRootHex)) != 0 {
		t.Fatal("kroot_gen.go's root is not the one in testdata/klookup.json")
	}
	assign := func(tb []byte) *kTreeProbe {
		a := &kTreeProbe{K: make([]frontend.Variable, kLeaves), Root: hexInt(kRootHex)}
		for i := range a.K {
			a.K[i] = kEntry(tb, i)
		}
		return a
	}
	shape := &kTreeProbe{K: make([]frontend.Variable, kLeaves)}
	if !ksolves(t, shape, assign(table)) {
		t.Fatal("the gadget's tree over k_table.bin does not have the root of kroot_gen.go")
	}
	changed := append([]byte{}, table...)
	changed[16*3000+5] ^= 1
	if ksolves(t, shape, assign(changed)) {
		t.Fatal("a table with one byte changed still has the root")
	}
}

// TestStory1726LookupAcceptsOnlyTheTablesEntry: for the ages at the ends of the table and of the tree, the table's own k is accepted on
// its path; a neighbouring k, another age's k, another age, a changed or swapped path element and another age's path are refused.
func TestStory1726LookupAcceptsOnlyTheTablesEntry(t *testing.T) {
	v := loadK(t)
	table := kTableFile(t)
	ccs := kGadget(t)
	for _, name := range []string{"0", "1", "12", "40", "57", "7908", "7909", "7910", "8191"} {
		c := v.at(t, name)
		age, k := num(c.Age), num(c.K)
		if k.Cmp(kEntry(table, int(age.Int64()))) != 0 {
			t.Fatalf("age %s: Rust's k is not the table's entry", name)
		}
		refuse := func(what string, a *kProbe) {
			t.Helper()
			if satisfies(t, ccs, a) {
				t.Errorf("age %s: %s was ACCEPTED", name, what)
			}
		}
		if !satisfies(t, ccs, kAssign(age, k, c.Path)) {
			t.Errorf("age %s: the table's own entry was refused", name)
		}
		refuse("k + 1", kAssign(age, plus(k, 1), c.Path))
		refuse("k - 1", kAssign(age, plus(k, -1), c.Path))
		for _, other := range []int{0, 1, 2, 11, 13, 7907, 7908, 7909} {
			if o := kEntry(table, other); o.Cmp(k) != 0 {
				refuse("the k of age "+big.NewInt(int64(other)).String(), kAssign(age, o, c.Path))
			}
		}
		refuse("the next age with this k and path", kAssign(plus(age, 1), k, c.Path))
		for _, level := range []int{0, 6, KTreeDepth - 1} {
			a := kAssign(age, k, c.Path)
			a.Path[level] = plus(num(c.Path[level]), 1)
			refuse("a changed path element", a)
		}
		swapped := kAssign(age, k, c.Path)
		swapped.Path[0], swapped.Path[1] = swapped.Path[1], swapped.Path[0]
		refuse("two path elements swapped", swapped)
		other := v.at(t, "1")
		if name == "1" {
			other = v.at(t, "12")
		}
		refuse("another age's path", kAssign(age, k, other.Path))
	}
}

// TestStory1726AgeWiderThan13BitsIsRefused: 8,192, other ages above the tree and field-sized ages. Each comes with the path of its low 13
// bits and the root that path reaches from the leaf (that age, k): the walk without the bound accepts it (the control), the gadget does not.
func TestStory1726AgeWiderThan13BitsIsRefused(t *testing.T) {
	v := loadK(t)
	lookup := kGadget(t)
	walk := compileK(t, &kPathProbe{})
	wide := compileK(t, &kWideProbe{})
	assign := func(c kLookupCase, out *big.Int) *kPathProbe {
		a := &kPathProbe{Age: num(c.Age), K: num(c.K), Out: out}
		for i, p := range c.Path {
			a.Path[i] = num(p)
		}
		return a
	}
	// the walk probe is not simply broken: it accepts an age that fits, with the table's root
	last := v.at(t, "8191")
	if !satisfies(t, walk, assign(last, num(v.Root))) {
		t.Fatal("the walk refuses age 8191 with the table's root")
	}
	if v.Wide[0].Age != "8192" {
		t.Fatal("the first wide age must be 8192")
	}
	if p1 := new(big.Int).Sub(ecc.BN254.ScalarField(), big.NewInt(1)); num(v.Wide[len(v.Wide)-1].Age).Cmp(p1) != 0 {
		t.Fatal("the last wide age must be the largest field element")
	}
	for _, c := range v.Wide {
		a := assign(c, num(c.AliasedRoot))
		control := &kWideProbe{Age: a.Age, K: a.K, Out: a.Out, Path: a.Path}
		if !satisfies(t, wide, control) {
			t.Fatalf("age %s: the control walk refuses it, so the refusal below would show nothing", c.Age)
		}
		if satisfies(t, walk, a) {
			t.Errorf("age %s was ACCEPTED by the walk: the age is not bounded to 13 bits", c.Age)
		}
		// the whole gadget refuses it too, but that is NOT evidence for the width check: a wide age's leaf never reaches the table's root
		if satisfies(t, lookup, kAssign(num(c.Age), num(c.K), c.Path)) {
			t.Errorf("age %s was ACCEPTED by the lookup", c.Age)
		}
	}
}

// TestStory1726OneDecompositionAndNoSecondIndex: the only value the prover supplies to the gadget beyond (age, k, path) is ONE 13-bit
// decomposition, of the age. No witness short of a Poseidon2 collision can show this (a leaf binds its age, so a second index accepts nothing more), so the shape is held.
func TestStory1726OneDecompositionAndNoSecondIndex(t *testing.T) {
	v := loadK(t)
	ccs := kGadget(t)
	nBits := stdbits.GetHints()[1]
	id := solver.GetHintID(nBits)
	spr, ok := ccs.(*bn254cs.SparseR1CS)
	if !ok {
		t.Fatalf("unexpected constraint system %T", ccs)
	}
	if len(spr.MHintsDependencies) != 1 || spr.MHintsDependencies[id] == "" || !strings.HasSuffix(spr.MHintsDependencies[id], "nBits") {
		t.Fatalf("the gadget's hints are %v, want gnark's bit decomposition alone", spr.MHintsDependencies)
	}
	c := v.at(t, "7909")
	var mu sync.Mutex
	var calls []string
	record := solver.OverrideHint(id, func(m *big.Int, in, out []*big.Int) error {
		mu.Lock()
		calls = append(calls, in[0].String()+"/"+big.NewInt(int64(len(out))).String())
		mu.Unlock()
		return nBits(m, in, out)
	})
	if !satisfies(t, ccs, kAssign(num(c.Age), num(c.K), c.Path), record) {
		t.Fatal("the honest lookup was refused")
	}
	if len(calls) != 1 || calls[0] != "7909/13" {
		t.Fatalf("decompositions (value/bits) %v, want one of the age into 13 bits", calls)
	}
}
