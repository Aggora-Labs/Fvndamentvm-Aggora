package payment

// Story 18.20 (D-831) `[CANDIDATE]`, the one-input circuit: criterion 2 (the census of hints and a dishonest answer of each kind), criterion 3
// (the single-wire sweep on at least 20 valid cases and the joint freedom search over the pairs of private wires that share an assertion) and
// the Go half of criterion 5 (every statement of the Rust generator through the solver). ../payment2/story_18_20_test.go is the same for the
// two-input circuit. Nothing here clears I-9: a refusal by the solver is evidence about the constraint system and these tests, not soundness.
//
// R1: a refusal counts only as a *bn254cs.UnsatisfiedConstraintError (errors.As), and its constraint id is logged. A hint error, a panic or
// a witness that cannot be built is never a refusal of a constraint.
//
// Helpers are prefixed hf1820 (the census of assertions, story_18_20_census_test.go, is another file of this package).

import (
	"bufio"
	"bytes"
	"crypto/sha256"
	"encoding/hex"
	"encoding/json"
	"errors"
	"fmt"
	"io/fs"
	"math/big"
	"os"
	"os/exec"
	"path/filepath"
	"reflect"
	"regexp"
	"runtime"
	"sort"
	"strconv"
	"strings"
	"sync"
	"testing"
	"time"

	"github.com/consensys/gnark-crypto/ecc"
	"github.com/consensys/gnark/constraint"
	bn254cs "github.com/consensys/gnark/constraint/bn254"
	"github.com/consensys/gnark/constraint/solver"
	"github.com/consensys/gnark/frontend"
)

const (
	hf1820Circuit = "one"

	// The two hint kinds of this compiled system, by the name gnark derives from the function (solver.GetHintName).
	hf1820NBits     = "github.com/consensys/gnark/std/math/bits.nBits"
	hf1820Remainder = "agc.local/plonk/payment.remainderHint"
)

// ---- criterion 2: the census of hints ---------------------------------------------------------------------------------------------------

// hf1820HintKey is one kind of hint call: the hint and its number of outputs (for nBits, the width of the decomposition).
type hf1820HintKey struct {
	Name  string
	Width int
}

// hf1820HintRows is the census, counted by READING the sources at baseline 1dafe3d3 (a prediction until the first run, which the no-test
// window of 2026-12-09 forbids; the run confirms or refutes it, and a refutation is fixed here only with the reading that explains it, R4):
//
//   - std/math/bits.toBinary makes ONE nBits hint per decomposition of a non-constant value (frontend/cs/scs/api.go ToBinary ->
//     bits.ToBinary; std/math/bits/conversion_binary.go: NewHint(nBits, NbDigits, v)); every width here is below the field's 254 bits, so
//     no MustBeLessOrEqCst comparison (and no other hint) is added. The module's only decomposition is spend.go `bits` = a.ToBinary.
//   - circuit.go Define: Epoch 32, K 128, City 16, Fee/Owed/Amount/V0/V1 64 (5), Stamp 32, Cipher0 and Cipher1 40 bytes each and Tag0 and
//     Tag1 4 bytes each at 8 (88): 97 decompositions.
//   - spend.go SpendChecks (called once): merkleRoot bits(index, 40); klookup.go kRootFrom bits(age, 13); owedHolds bits(rem, 64) and
//     bits(deficit = 2^64 - k, 65): 4. The sponge (hash.go, klookup_hash.go) and blobWords decompose nothing.
//   - Total nBits 97 + 4 = 101: width 8: 88, 13: 1, 16: 1, 32: 2, 40: 1, 64: 6, 65: 1, 128: 1.
//   - remainderHint: one per owedHolds, so 1, of 1 output and 2 inputs (amount, k).
//   - No other hint: AssertIsDifferent is not called here (and in the two-input circuit it is the constraint res*(a-b) = 1 of scs Inverse,
//     frontend/cs/scs/api.go:188, no hint); IsZero (InvZeroHint), Cmp, AssertIsLessOrEqual and Commit are not called by these circuits.
var hf1820HintRows = []struct {
	key      hf1820HintKey
	count    int
	sites    string
	pinnedBy string
}{
	{hf1820HintKey{hf1820NBits, 8}, 88, "Cipher0[0..39], Cipher1[0..39], Tag0[0..3], Tag1[0..3] (circuit.go, why:range)", hf1820BitsPin},
	{hf1820HintKey{hf1820NBits, 13}, 1, "Age (klookup.go kRootFrom, why:k_age)", hf1820BitsPin + "; its bits also choose the k tree's sides"},
	{hf1820HintKey{hf1820NBits, 16}, 1, "City (circuit.go, why:city)", hf1820BitsPin},
	{hf1820HintKey{hf1820NBits, 32}, 2, "Epoch, Stamp (circuit.go, why:range)", hf1820BitsPin},
	{hf1820HintKey{hf1820NBits, 40}, 1, "Index (spend.go merkleRoot, why:range)", hf1820BitsPin + "; its bits also choose the note tree's sides"},
	{hf1820HintKey{hf1820NBits, 64}, 6, "Fee, Owed, Amount, V0, V1 (circuit.go, why:range) and rem (spend.go owedHolds, why:range)", hf1820BitsPin},
	{hf1820HintKey{hf1820NBits, 65}, 1, "2^64 - K (spend.go owedHolds, why:k_bound)", hf1820BitsPin},
	{hf1820HintKey{hf1820NBits, 128}, 1, "K (circuit.go, why:range)", hf1820BitsPin},
	{hf1820HintKey{hf1820Remainder, 1}, 1, "rem of the owed equation (spend.go owedHolds)",
		"bits(rem, 64) (why:range) and amount*(2^64-k) + 2^64-1 == owed*2^64 + rem (why:owed): one value of rem in [0, 2^64) holds it"},
}

const hf1820BitsPin = "each output bit AssertIsBoolean, and sum 2^i*b_i == the input (AssertIsEqual), std/math/bits toBinary"

// The totals the rows must add up to (stated twice on purpose: a row edited without its total fails).
const (
	hf1820WantNBits     = 101
	hf1820WantRemainder = 1
)

// hf1820Widths are the decomposition widths of criterion 2; each must have a call in this system (the census pins it).
var hf1820Widths = []int{8, 13, 16, 32, 40, 64, 65, 128}

type hf1820HintCall struct {
	Name          string
	Width, Inputs int
}

// hf1820Hints lists every hint instruction of the compiled system, in instruction order.
func hf1820Hints(t testing.TB, ccs constraint.ConstraintSystem) (*bn254cs.SparseR1CS, []hf1820HintCall) {
	t.Helper()
	spr, ok := ccs.(*bn254cs.SparseR1CS)
	if !ok {
		t.Fatalf("unexpected constraint system %T", ccs)
	}
	var h constraint.HintMapping
	var calls []hf1820HintCall
	for i := 0; i < spr.GetNbInstructions(); i++ {
		bp, ok := spr.Blueprints[spr.Instructions[i].BlueprintID].(constraint.BlueprintHint)
		if !ok {
			continue
		}
		bp.DecompressHint(&h, spr.GetInstruction(i))
		name, ok := spr.MHintsDependencies[h.HintID]
		if !ok {
			name = fmt.Sprintf("<hint id %d not in MHintsDependencies>", h.HintID)
		}
		calls = append(calls, hf1820HintCall{name, int(h.OutputRange.End - h.OutputRange.Start), len(h.Inputs)})
	}
	return spr, calls
}

// TestStory1820TheHintCensus: every hint of the compiled one-input system, by kind and width, is exactly the pinned census; the kinds are
// nBits and remainderHint and nothing else (no InvZeroHint: no inverse is chosen by the prover).
func TestStory1820TheHintCensus(t *testing.T) {
	ccs, _ := setup(t)
	spr, calls := hf1820Hints(t, ccs)

	want := map[hf1820HintKey]int{}
	totals := map[string]int{}
	for _, r := range hf1820HintRows {
		want[r.key] = r.count
		totals[r.key.Name] += r.count
	}
	if totals[hf1820NBits] != hf1820WantNBits || totals[hf1820Remainder] != hf1820WantRemainder {
		t.Fatalf("the census rows add up to %v, the stated totals are nBits %d and remainderHint %d", totals, hf1820WantNBits, hf1820WantRemainder)
	}

	var kinds []string
	for _, name := range spr.MHintsDependencies {
		kinds = append(kinds, name)
		if strings.Contains(name, "InvZeroHint") {
			t.Errorf("the system has %s: a prover-chosen inverse (IsZero or a hinted inverse) entered the circuit", name)
		}
	}
	sort.Strings(kinds)
	wantKinds := []string{hf1820NBits, hf1820Remainder}
	sort.Strings(wantKinds)
	if !reflect.DeepEqual(kinds, wantKinds) {
		t.Errorf("hint kinds %v, want exactly %v", kinds, wantKinds)
	}

	got := map[hf1820HintKey]int{}
	for _, c := range calls {
		got[hf1820HintKey{c.Name, c.Width}]++
		wantIn := map[string]int{hf1820NBits: 1, hf1820Remainder: 2}[c.Name]
		if c.Inputs != wantIn {
			t.Errorf("a %s call of width %d has %d inputs, want %d", c.Name, c.Width, c.Inputs, wantIn)
		}
	}
	var keys []hf1820HintKey
	for k := range got {
		keys = append(keys, k)
	}
	for k := range want {
		if _, ok := got[k]; !ok {
			keys = append(keys, k)
		}
	}
	sort.Slice(keys, func(i, j int) bool {
		if keys[i].Name != keys[j].Name {
			return keys[i].Name < keys[j].Name
		}
		return keys[i].Width < keys[j].Width
	})
	for _, k := range keys {
		if got[k] != want[k] {
			t.Errorf("%s of width %d: %d calls, the census pins %d", k.Name, k.Width, got[k], want[k])
		}
	}
	for _, r := range hf1820HintRows {
		t.Logf("%-50s width %3d  x%-3d  %s; pinned by: %s", r.key.Name, r.key.Width, got[r.key], r.sites, r.pinnedBy)
	}
	t.Logf("%d hint instructions in %d instructions", len(calls), spr.GetNbInstructions())
}

// hf1820HintID is the id the compiled system gives the hint of that name.
func hf1820HintID(t testing.TB, ccs constraint.ConstraintSystem, name string) solver.HintID {
	t.Helper()
	spr, ok := ccs.(*bn254cs.SparseR1CS)
	if !ok {
		t.Fatalf("unexpected constraint system %T", ccs)
	}
	for id, n := range spr.MHintsDependencies {
		if n == name {
			return id
		}
	}
	t.Fatalf("no hint %s in the compiled system", name)
	return 0
}

// hf1820HonestBits is nBits: the low len(out) bits of v.
func hf1820HonestBits(v *big.Int, out []*big.Int) {
	for i := range out {
		out[i].SetUint64(uint64(v.Bit(i)))
	}
}

// hf1820Lie is one dishonest nBits answer; `applies` says whether it differs from the honest one for that value and width.
type hf1820Lie struct {
	name    string
	applies func(v *big.Int, w int) bool
	answer  func(q, v *big.Int, out []*big.Int)
}

// The outputs of a hint are exactly its width, so "a longer bit string" is the top slot set where the value has none (the value plus
// 2^(w-1)), and "a shorter one" the highest set bit cleared. Each lie but the first breaks the recomposition; the first keeps it and breaks
// a bit's boolean constraint.
var hf1820Lies = []hf1820Lie{
	{"a_bit_of_two_carried_by_the_next", func(v *big.Int, w int) bool { return w >= 2 }, func(q, v *big.Int, out []*big.Int) {
		hf1820HonestBits(v, out)
		out[0].Add(out[0], big.NewInt(2))                // b0 + 2
		out[1].Sub(out[1], big.NewInt(1)).Mod(out[1], q) // b1 - 1: 2*2^0 - 1*2^1 = 0, the sum still holds
	}},
	{"the_bits_of_v_plus_1", func(v *big.Int, w int) bool { return true }, func(q, v *big.Int, out []*big.Int) {
		hf1820HonestBits(new(big.Int).Add(v, big.NewInt(1)), out)
	}},
	{"too_few_the_highest_set_bit_cleared", func(v *big.Int, w int) bool { return v.Sign() != 0 }, func(q, v *big.Int, out []*big.Int) {
		hf1820HonestBits(new(big.Int).SetBit(v, v.BitLen()-1, 0), out)
	}},
	{"too_many_the_top_slot_set", func(v *big.Int, w int) bool { return v.Bit(w-1) == 0 }, func(q, v *big.Int, out []*big.Int) {
		hf1820HonestBits(v, out)
		out[len(out)-1].SetUint64(1)
	}},
}

// A SITE is one nBits call of the compiled system, named by its width w and its index k among the calls of that width in the solver's order
// (Story 18.20 review P8: a lie at ONE call site at a time, every site of every width).
//
// Why an index and not the value: a hint override holds no knowledge of which instruction calls it, only the inputs; and many calls of one
// width decompose one value (most of the 88 ciphertext and tag bytes, V0 = V1, a zero fee), so a stateless override that lies to every call of
// (width, value) lies at several sites at once, and a refusal by any of them hides a site that checks nothing (the census mutant "the city's
// bits asked of the hint and never checked" in the two-input circuit, where CityA = CityB is possible). Counting the calls of width w and
// lying at call k alone names one instruction, PROVIDED the order of the calls is fixed.
//
// Why the order is fixed: every solve here runs with solver.WithNbTasks(1). On one task the solver runs every level of the compiled system
// in order, each level's instructions in order, sequentially in the calling goroutine (vendor/github.com/consensys/gnark/constraint/bn254/
// solver.go, run: `if maxCPU <= 1.0 || s.nbTasks == 1 { ... sequentially ... }`), so the n-th call of width w is the same instruction in every
// solve whose answers before it are the same: the recording solve (all honest) and a lying solve agree on every call up to and including
// the lie. On the default task count (runtime.NumCPU()) a level of more than 50 instructions is cut among workers, the order of its hint
// calls changes from solve to solve, and a counter would name a different instruction each time. The parallelism is over the sites
// instead: each (site, lie) is an independent solve on one task, run on runtime.NumCPU() workers (hf1820Parallel).

// hf1820LyingAt answers `answer` at call k of width w (counted in the order of a solve on ONE task: pass solver.WithNbTasks(1) with it),
// honestly at every other call. reached reports whether the solve got to that call: a refusal before it would not be the lie's.
func hf1820LyingAt(id solver.HintID, w, k int, answer func(q, v *big.Int, out []*big.Int)) (opt solver.Option, reached func() bool) {
	var mu sync.Mutex
	n, hit := 0, false
	opt = solver.OverrideHint(id, func(q *big.Int, in, out []*big.Int) error {
		mu.Lock() // one task calls it from one goroutine; the lock only keeps a misuse from racing
		defer mu.Unlock()
		if len(out) == w {
			n++
			if n-1 == k {
				hit = true
				answer(q, in[0], out)
				return nil
			}
		}
		hf1820HonestBits(in[0], out)
		return nil
	})
	return opt, func() bool { mu.Lock(); defer mu.Unlock(); return hit }
}

// hf1820Sites solves the assignment on ONE task with an honest nBits (through the override path) that records the value of every call, by
// width, in the order of the calls: sites[w][k] is the value at call k of width w. The solve must be accepted.
func hf1820Sites(t *testing.T, ccs constraint.ConstraintSystem, id solver.HintID, a *Circuit) map[int][]*big.Int {
	t.Helper()
	var mu sync.Mutex
	sites := map[int][]*big.Int{}
	rec := solver.OverrideHint(id, func(_ *big.Int, in, out []*big.Int) error {
		hf1820HonestBits(in[0], out)
		mu.Lock()
		defer mu.Unlock()
		sites[len(out)] = append(sites[len(out)], new(big.Int).Set(in[0]))
		return nil
	})
	if err := hf1820Solve(ccs, a, solver.WithNbTasks(1), rec); err != nil {
		t.Fatalf("control: the valid case is refused with an honest nBits through the override path: %v", err)
	}
	return sites
}

// hf1820SiteVerdict is one lying solve's outcome.
type hf1820SiteVerdict struct {
	err     error
	reached bool   // the solve got to the lied call
	problem string // the solve panicked
}

// hf1820EveryNBitsSite is criterion 2's nBits half: for each width, the honest answer at its first site through the same override path on one
// task is accepted (the control), and each lie at each site where it changes the answer, alone, is refused by a constraint (R1). Runtime:
// (the sum over the sites of the lies that apply) solves of one task each, on runtime.NumCPU() workers; a refused solve stops at its first
// unsatisfied constraint, so it costs at most one whole solve.
func hf1820EveryNBitsSite(t *testing.T, ccs constraint.ConstraintSystem, id solver.HintID, valid func() *Circuit, sites map[int][]*big.Int) {
	type job struct{ w, k, lie int }
	var jobs []job
	nSites := 0
	for _, w := range hf1820Widths {
		nSites += len(sites[w])
		for k, x := range sites[w] {
			for l, lie := range hf1820Lies {
				if lie.applies(x, w) {
					jobs = append(jobs, job{w, k, l})
				}
			}
		}
	}
	start := time.Now()
	res := hf1820Parallel(len(jobs), func(i int) hf1820SiteVerdict {
		j := jobs[i]
		opt, reached := hf1820LyingAt(id, j.w, j.k, hf1820Lies[j.lie].answer)
		err := hf1820Solve(ccs, valid(), solver.WithNbTasks(1), opt)
		return hf1820SiteVerdict{err: err, reached: reached()}
	}, func(i int, why any) hf1820SiteVerdict {
		return hf1820SiteVerdict{problem: fmt.Sprintf("panicked: %v", why)}
	})
	t.Logf("%d lies at %d nBits sites: %.1f s on %d workers, one solver task each", len(jobs), nSites, time.Since(start).Seconds(), runtime.NumCPU())

	listed := map[int]bool{}
	for _, w := range hf1820Widths {
		w := w
		listed[w] = true
		t.Run(fmt.Sprintf("nbits_width_%d", w), func(t *testing.T) {
			vs := sites[w]
			if len(vs) == 0 {
				t.Fatalf("no nBits call of width %d in the compiled system: the census pins one, so the circuit changed", w)
			}
			distinct := map[string]int{}
			for _, x := range vs {
				distinct[x.String()]++
			}
			t.Logf("width %d: %d sites, %d distinct values (each site is lied to alone)", w, len(vs), len(distinct))
			t.Run("honest_control", func(t *testing.T) {
				opt, reached := hf1820LyingAt(id, w, 0, func(_, x *big.Int, out []*big.Int) { hf1820HonestBits(x, out) })
				if err := hf1820Solve(ccs, valid(), solver.WithNbTasks(1), opt); err != nil {
					t.Fatalf("the honest answer through the override path is refused: %v", err)
				}
				if !reached() {
					t.Fatalf("the solve never made call 0 of width %d", w)
				}
			})
			for l, lie := range hf1820Lies {
				l, lie := l, lie
				t.Run(lie.name, func(t *testing.T) {
					tried := 0
					for i, j := range jobs {
						if j.w != w || j.lie != l {
							continue
						}
						tried++
						r, what := res[i], fmt.Sprintf("width %d, site %d of %d (value %s), %s", w, j.k, len(vs), vs[j.k], lie.name)
						switch {
						case r.problem != "":
							t.Errorf("%s: %s", what, r.problem)
						case !r.reached && r.err == nil:
							t.Errorf("%s: the solve never made this call (the order of the calls changed between solves) and was accepted", what)
						case !r.reached:
							t.Errorf("%s: refused BEFORE the lied call, so the refusal is not the lie's: %v", what, r.err)
						default:
							hf1820NamedRefusal(t, what, r.err)
						}
					}
					if tried == 0 {
						t.Fatalf("no call of width %d decomposes a value this lie changes (values %v)", w, vs)
					}
				})
			}
		})
	}
	for w := range sites {
		if !listed[w] {
			t.Errorf("an nBits call of width %d that this test has no row for", w)
		}
	}
}

// hf1820Solve solves the assignment; a witness that cannot be built is an error that is not a constraint's.
func hf1820Solve(ccs constraint.ConstraintSystem, a *Circuit, opts ...solver.Option) error {
	wit, err := frontend.NewWitness(a, ecc.BN254.ScalarField())
	if err != nil {
		return fmt.Errorf("the witness cannot be built: %w", err)
	}
	return ccs.IsSolved(wit, opts...)
}

// hf1820Judge: accepted, or refused by a constraint (R1); any other error is returned as a problem.
func hf1820Judge(ccs constraint.ConstraintSystem, a *Circuit, opts ...solver.Option) (accepted bool, problem error) {
	err := hf1820Solve(ccs, a, opts...)
	if err == nil {
		return true, nil
	}
	var uce *bn254cs.UnsatisfiedConstraintError
	if errors.As(err, &uce) {
		return false, nil
	}
	return false, err
}

// hf1820NamedRefusal passes only on an UnsatisfiedConstraintError (R1) and logs its constraint id.
func hf1820NamedRefusal(t *testing.T, what string, err error) {
	t.Helper()
	var uce *bn254cs.UnsatisfiedConstraintError
	switch {
	case err == nil:
		t.Errorf("%s: ACCEPTED", what)
	case !errors.As(err, &uce):
		t.Errorf("%s: refused, but not by a constraint (R1): %v", what, err)
	default:
		t.Logf("%s: refused at constraint #%d", what, uce.CID)
	}
}

// hf1820Rem is the honest remainder of the owed equation, (2^64 - k)*amount + 2^64-1 mod 2^64 (spend.go remainderFn, written again so that
// a substituted remainderFn cannot change the control).
func hf1820Rem(amount, k *big.Int) *big.Int {
	n := new(big.Int).Sub(scale, k)
	n.Mul(n, amount).Add(n, scaleM1)
	return n.Mod(n, scale)
}

// TestStory1820EveryHintKindRefusesADishonestAnswer: for each width of nBits, each dishonest answer at EACH call site of that width, one site
// at a time (hf1820EveryNBitsSite), is refused by a constraint, and the honest answer through the same override path is accepted (the
// control); a remainder outside 64 bits that keeps the owed equation true is refused by the remainder's range check.
//
// Runtime (an estimate: no solve is timed in this no-test window): 101 sites x at most 4 lies = at most 404 solves of this 57,872-constraint
// system on one task, about 30 ms each at most (a refusal stops early): at most about 12 s of CPU, about 2 s on 8 workers; in the mutation
// suite (3 mutants at once) about 5 s more a mutant run.
func TestStory1820EveryHintKindRefusesADishonestAnswer(t *testing.T) {
	ccs, v := setup(t)
	valid := &byName(t, v, "valid").W
	id := hf1820HintID(t, ccs, hf1820NBits)
	sites := hf1820Sites(t, ccs, id, valid.Assignment())
	hf1820EveryNBitsSite(t, ccs, id, valid.Assignment, sites)

	t.Run("remainder", func(t *testing.T) {
		p := ecc.BN254.ScalarField()
		amount, k, owed, fee := num(valid.Amount), num(valid.K), num(valid.Owed), num(valid.Fee)
		honest := hf1820Rem(amount, k)
		max64 := new(big.Int).Sub(scale, big.NewInt(1))
		run := func(name string, rem *big.Int, dOwed, dFee int64, control bool) {
			t.Run(name, func(t *testing.T) {
				a := valid.Assignment()
				a.Owed = new(big.Int).Add(owed, big.NewInt(dOwed))
				a.Fee = new(big.Int).Add(fee, big.NewInt(dFee))
				restore := SubstituteRemainderHint(func(_, _ *big.Int) *big.Int { return new(big.Int).Set(rem) })
				defer restore()
				err := hf1820Solve(ccs, a)
				if control {
					if err != nil {
						t.Fatalf("the honest remainder through the substitute is refused: %v", err)
					}
					return
				}
				hf1820NamedRefusal(t, name, err)
			})
		}
		run("honest_control", honest, 0, 0, true)
		// owed - 1 and fee + 1 keep conservation; rem + 2^64 keeps owed*2^64 + rem: only the 64-bit check on rem can refuse it.
		if owed.Sign() == 0 || fee.Cmp(max64) == 0 {
			t.Fatalf("the valid case has owed 0 or the largest fee: it cannot carry the lie above 2^64")
		}
		run("above_2_64_owed_one_less", new(big.Int).Add(honest, scale), -1, 1, false)
		// owed + 1 and fee - 1; rem - 2^64 is "negative", a field element near p.
		if fee.Sign() == 0 || owed.Cmp(max64) == 0 {
			t.Fatalf("the valid case has fee 0 or the largest owed: it cannot carry the negative lie")
		}
		run("negative_owed_one_more", new(big.Int).Mod(new(big.Int).Sub(honest, scale), p), 1, -1, false)
	})
}

// TestStory1820SubstituteRemainderHintHasNoProductionCaller: the test hook that swaps the remainder hint is defined once and named, outside
// comments, only by _test.go files anywhere under circuits/plonk (vendor, target and testdata skipped).
func TestStory1820SubstituteRemainderHintHasNoProductionCaller(t *testing.T) {
	hf1820NoProductionCaller(t, "..")
}

func hf1820NoProductionCaller(t *testing.T, root string) {
	t.Helper()
	const hook = "SubstituteRemainderHint"
	var defs, testRefs int
	var bad []string
	err := filepath.WalkDir(root, func(path string, d fs.DirEntry, err error) error {
		if err != nil {
			return err
		}
		if d.IsDir() {
			if path != root && (d.Name() == "vendor" || d.Name() == "target" || d.Name() == "testdata" || strings.HasPrefix(d.Name(), ".")) {
				return filepath.SkipDir
			}
			return nil
		}
		if !strings.HasSuffix(path, ".go") {
			return nil
		}
		b, err := os.ReadFile(path)
		if err != nil {
			return err
		}
		for i, line := range strings.Split(string(b), "\n") {
			if !strings.Contains(line, hook) {
				continue
			}
			s := strings.TrimSpace(line)
			switch {
			case strings.HasSuffix(path, "_test.go"):
				testRefs++
			case strings.HasPrefix(s, "func "+hook+"("):
				defs++
			case strings.HasPrefix(s, "//"):
				// a comment names it
			default:
				bad = append(bad, fmt.Sprintf("%s:%d: %s", path, i+1, s))
			}
		}
		return nil
	})
	if err != nil {
		t.Fatal(err)
	}
	if defs != 1 {
		t.Errorf("%d definitions of %s found (want 1): the walk is not reading circuits/plonk/payment/spend.go", defs, hook)
	}
	if testRefs == 0 {
		t.Errorf("no _test.go file names %s: the walk is not reading the tests", hook)
	}
	for _, b := range bad {
		t.Errorf("a caller of the test hook outside a _test.go file: %s", b)
	}
	t.Logf("%s: %d definition, %d test references, %d other callers", hook, defs, testRefs, len(bad))
}

// ---- criterion 3 (a): the single-wire sweep ---------------------------------------------------------------------------------------------

// hf1820Wire is one variable of the circuit (an array element is its own wire).
type hf1820Wire struct {
	Name   string
	Public bool
	At     func(a *Circuit) reflect.Value
}

func hf1820Wires(t testing.TB) []hf1820Wire {
	t.Helper()
	typ := reflect.TypeOf(Circuit{})
	var ws []hf1820Wire
	for i := 0; i < typ.NumField(); i++ {
		i, f := i, typ.Field(i)
		pub := strings.Contains(f.Tag.Get("gnark"), "public")
		switch f.Type.Kind() {
		case reflect.Interface:
			ws = append(ws, hf1820Wire{f.Name, pub, func(a *Circuit) reflect.Value { return reflect.ValueOf(a).Elem().Field(i) }})
		case reflect.Array:
			for j := 0; j < f.Type.Len(); j++ {
				j := j
				ws = append(ws, hf1820Wire{fmt.Sprintf("%s[%d]", f.Name, j), pub, func(a *Circuit) reflect.Value {
					return reflect.ValueOf(a).Elem().Field(i).Index(j)
				}})
			}
		default:
			t.Fatalf("field %s of an unexpected kind", f.Name)
		}
	}
	return ws
}

// hf1820AddTo adds d to the wire's value.
func hf1820AddTo(a *Circuit, w hf1820Wire, d *big.Int) error {
	f := w.At(a)
	var x *big.Int
	switch v := f.Interface().(type) {
	case int:
		x = big.NewInt(int64(v))
	case *big.Int:
		x = new(big.Int).Set(v)
	default:
		return fmt.Errorf("%s: unhandled variable type %T", w.Name, v)
	}
	f.Set(reflect.ValueOf(x.Add(x, d)))
	return nil
}

// hf1820Parallel runs job(0..n-1) on runtime.NumCPU() workers; a panic in a job is its result's problem, never the test binary's crash.
func hf1820Parallel[T any](n int, job func(i int) T, broken func(i int, why any) T) []T {
	out := make([]T, n)
	next := make(chan int)
	var wg sync.WaitGroup
	for k := 0; k < runtime.NumCPU(); k++ {
		wg.Add(1)
		go func() {
			defer wg.Done()
			for i := range next {
				func() {
					defer func() {
						if r := recover(); r != nil {
							out[i] = broken(i, r)
						}
					}()
					out[i] = job(i)
				}()
			}
		}()
	}
	for i := 0; i < n; i++ {
		next <- i
	}
	close(next)
	wg.Wait()
	return out
}

type hf1820Verdict struct {
	accepted bool
	problem  string // a refusal not by a constraint (R1), or a broken witness
}

// hf1820FreeWires perturbs every variable of the assignment alone (+1, -1, +p/2), public and private, every other variable as it is, and
// returns, in field order, the names of those with an accepted change (the one helper of this package's sweeps; cases_test.go freeWires is
// the Story 17.26a original, kept as it is). Each solve runs on one solver task; the wires run on runtime.NumCPU() workers.
func hf1820FreeWires(t *testing.T, ccs constraint.ConstraintSystem, fresh func() *Circuit) (free, problems []string) {
	t.Helper()
	ws := hf1820Wires(t)
	p := ecc.BN254.ScalarField()
	deltas := []*big.Int{big.NewInt(1), big.NewInt(-1), new(big.Int).Rsh(p, 1)}
	res := hf1820Parallel(len(ws), func(i int) hf1820Verdict {
		for _, d := range deltas {
			a := fresh()
			if err := hf1820AddTo(a, ws[i], d); err != nil {
				return hf1820Verdict{problem: err.Error()}
			}
			ok, problem := hf1820Judge(ccs, a, solver.WithNbTasks(1))
			if problem != nil {
				return hf1820Verdict{problem: fmt.Sprintf("%s %+d: %v", ws[i].Name, d, problem)}
			}
			if ok {
				return hf1820Verdict{accepted: true}
			}
		}
		return hf1820Verdict{}
	}, func(i int, why any) hf1820Verdict {
		return hf1820Verdict{problem: fmt.Sprintf("%s: panic %v", ws[i].Name, why)}
	})
	for i, r := range res {
		if r.problem != "" {
			problems = append(problems, r.problem)
		}
		if r.accepted {
			free = append(free, ws[i].Name)
		}
	}
	return free, problems
}

// hf1820SweepCases are the valid cases of testdata/cases.json at the edges of criterion 5 (age 0, 1 and the table's last row, the largest
// note at k 2^64 and at k 0, the zero note, the circuit's city bounds, the first, a high and the last leaf, both outputs to the spender and to a
// key nobody holds, the handshake trailer and a trailer hash of p-1, all-zero and all-255 bytes, sk 0 and p-1, zero blindings, the largest
// epoch). FAIL below hf1820MinSweepCases.
var hf1820SweepCases = []string{
	"valid", "age_0_owes_nothing", "age_1", "age_8191", "largest_note", "largest_note_at_k_zero", "zero_note", "city_0", "city_65535",
	"index_0", "index_2_pow_32", "index_last_leaf", "both_outputs_to_the_spender", "zero_value_output_to_a_key_nobody_holds",
	"handshake_trailer", "trailer_hash_p_minus_1", "bytes_all_zero", "bytes_all_255", "sk_zero", "sk_p_minus_1", "blindings_zero",
	"epoch_u32_max",
}

const (
	hf1820MinSweepCases = 20
	// hf1820GenSweep: with AGC_GEN_BIN set, the first this many statements of `gen one --seed 1820 --edges-only` are swept too.
	hf1820GenSweep = 20
	hf1820GenSeed  = 1820
)

// hf1820TodaysFree is the free set of Story 17.26a (cases_test.go TestStory1726aEverySingleWireIsPinned): the city alone. freedom.json
// carries the same list with its reason; the two must agree, so lengthening it is a reviewed change of both.
var hf1820TodaysFree = []string{"City"}

type hf1820SweepCase struct {
	name string
	w    *Witness
}

// TestStory1820TheSingleWireSweepOnTheEdgeCases: on at least 20 valid edge cases (plus the generator's first 20 edge statements when AGC_GEN_BIN is set),
// the set of variables with an accepted single change is exactly the committed free set.
func TestStory1820TheSingleWireSweepOnTheEdgeCases(t *testing.T) {
	ccs, v := setup(t)
	fr := hf1820LoadFreedom(t)
	var single []string
	for _, s := range fr.Single {
		single = append(single, s.Wire)
	}
	if !reflect.DeepEqual(single, hf1820TodaysFree) {
		t.Fatalf("freedom.json's single-wire list for %q is %v, this test's is %v: they must be the same list", hf1820Circuit, single, hf1820TodaysFree)
	}
	var cases []hf1820SweepCase
	for _, name := range hf1820SweepCases {
		c := byName(t, v, name)
		if c.Expect != "accept" {
			t.Fatalf("%s is not a valid case (expect %q)", name, c.Expect)
		}
		cases = append(cases, hf1820SweepCase{name, &c.W})
	}
	if os.Getenv("AGC_GEN_BIN") != "" {
		bin := hf1820GenBin(t)
		var gen []hf1820SweepCase
		_, sum, err := hf1820Gen(bin, []string{"gen", hf1820Circuit, "--seed", strconv.Itoa(hf1820GenSeed), "--edges-only"}, func(raw []byte) error {
			if len(gen) == hf1820GenSweep {
				return nil
			}
			l, err := hf1820DecodeLine(raw)
			if err != nil {
				return err
			}
			gen = append(gen, hf1820SweepCase{"gen_" + l.Name, &l.W})
			return nil
		})
		if err != nil {
			t.Fatalf("the generator: %v", err)
		}
		if len(gen) < hf1820GenSweep {
			t.Fatalf("the generator wrote %d edge statements (summary %+v), the sweep takes %d", len(gen), sum, hf1820GenSweep)
		}
		cases = append(cases, gen...)
	}
	if len(cases) < hf1820MinSweepCases {
		t.Fatalf("%d valid cases to sweep, the criterion asks for at least %d", len(cases), hf1820MinSweepCases)
	}
	for _, c := range cases {
		c := c
		t.Run(c.name, func(t *testing.T) {
			if ok, problem := hf1820Judge(ccs, c.w.Assignment()); !ok {
				t.Fatalf("control: the case itself is refused: %v", problem)
			}
			free, problems := hf1820FreeWires(t, ccs, c.w.Assignment)
			for _, p := range problems {
				t.Error(p)
			}
			if !reflect.DeepEqual(free, hf1820TodaysFree) {
				t.Errorf("variables with an accepted single change: %v, want %v (anything else is an under-constraint, R6)", free, hf1820TodaysFree)
			}
		})
	}
}

// ---- criterion 3 (b): the joint freedom search ------------------------------------------------------------------------------------------

const hf1820FreedomPath = "../testdata/freedom.json"

// hf1820FreedomFile is testdata/freedom.json: per circuit, the single wires with an accepted change and the accepted compensating changes
// of two wires, each with the reason it moves no money and breaks no privacy. Only a reviewed commit lengthens it.
type hf1820FreedomFile struct {
	Story    string                       `json:"story"`
	Note     string                       `json:"note"`
	Circuits map[string]hf1820FreeCircuit `json:"circuits"`
}

type hf1820FreeCircuit struct {
	Single []struct {
		Wire   string `json:"wire"`
		Reason string `json:"reason"`
	} `json:"single"`
	Pairs []hf1820FreePair `json:"pairs"`
}

// hf1820FreePair: the change wires[0] += d, wires[1] -= c*d, for each d listed.
type hf1820FreePair struct {
	Wires  [2]string `json:"wires"`
	C      string    `json:"c"`
	D      []int     `json:"d"`
	Reason string    `json:"reason"`
}

func hf1820LoadFreedom(t testing.TB) hf1820FreeCircuit {
	t.Helper()
	b, err := os.ReadFile(hf1820FreedomPath)
	if err != nil {
		t.Fatal(err)
	}
	var f hf1820FreedomFile
	dec := json.NewDecoder(bytes.NewReader(b))
	dec.DisallowUnknownFields()
	if err := dec.Decode(&f); err != nil {
		t.Fatalf("%s: %v", hf1820FreedomPath, err)
	}
	c, ok := f.Circuits[hf1820Circuit]
	if !ok {
		t.Fatalf("%s has no circuit %q", hf1820FreedomPath, hf1820Circuit)
	}
	for _, s := range c.Single {
		if strings.TrimSpace(s.Reason) == "" {
			t.Fatalf("%s: the free wire %s has no reason", hf1820FreedomPath, s.Wire)
		}
	}
	for _, p := range c.Pairs {
		if strings.TrimSpace(p.Reason) == "" || len(p.D) == 0 {
			t.Fatalf("%s: the pair entry %v has no reason or no d", hf1820FreedomPath, p)
		}
	}
	return c
}

// hf1820Levels: every level in the full search, else the two lowest, the middle and the two highest.
func hf1820Levels(depth int, full bool) []int {
	if full {
		ls := make([]int, depth)
		for i := range ls {
			ls[i] = i
		}
		return ls
	}
	return []int{0, 1, depth / 2, depth - 2, depth - 1}
}

// hf1820Pairs are criterion 3's pairs of PRIVATE wires that share an assertion in this circuit: Amount with V0 and V1 (conservation), Stamp
// with Age (the age equation), Age with K (the lookup), K with Amount (the demurrage equation), Index with each Path sibling and Age with each
// KPath sibling (the two walks), and each slot's Pk, V and R (its note hash).
func hf1820Pairs(full bool) [][2]string {
	ps := [][2]string{{"Amount", "V0"}, {"Amount", "V1"}, {"Stamp", "Age"}, {"Age", "K"}, {"K", "Amount"},
		{"Pk0", "V0"}, {"Pk0", "R0"}, {"V0", "R0"}, {"Pk1", "V1"}, {"Pk1", "R1"}, {"V1", "R1"}}
	for _, i := range hf1820Levels(TreeDepth, full) {
		ps = append(ps, [2]string{"Index", fmt.Sprintf("Path[%d]", i)})
	}
	for _, i := range hf1820Levels(KTreeDepth, full) {
		ps = append(ps, [2]string{"Age", fmt.Sprintf("KPath[%d]", i)})
	}
	return ps
}

type hf1820Coef struct {
	label string
	c     *big.Int
}

// hf1820Coefs are the constants the assertions multiply by (criterion 3): -1, 1, 2^8 (byte packing), 2^64 (the demurrage scale), 2^64 - k
// for the case's k, and the bit weights 2^i of the decompositions. FULL: 2^i for every i in [0, 128] (the widest decomposition is 128 bits,
// so every weight of every width and every 2^w). DEFAULT: 2^i for i < 13 (the age's weights) and 2^w for each width w.
func hf1820Coefs(full bool, ks map[string]*big.Int) []hf1820Coef {
	cs := []hf1820Coef{{"-1", big.NewInt(-1)}}
	var exps []int
	if full {
		for i := 0; i <= 128; i++ {
			exps = append(exps, i)
		}
	} else {
		for i := 0; i < 13; i++ {
			exps = append(exps, i)
		}
		exps = append(exps, 13, 16, 32, 40, 64, 65, 128)
	}
	for _, e := range exps {
		cs = append(cs, hf1820Coef{fmt.Sprintf("2^%d", e), new(big.Int).Lsh(big.NewInt(1), uint(e))})
	}
	var labels []string
	for l := range ks {
		labels = append(labels, l)
	}
	sort.Strings(labels)
	for _, l := range labels {
		cs = append(cs, hf1820Coef{"2^64-" + l, new(big.Int).Sub(scale, ks[l])})
	}
	return cs
}

// hf1820Move is the change w1 += d, w2 -= c*d.
type hf1820Move struct {
	w1, w2 string
	c      hf1820Coef
	d      int
}

func (m hf1820Move) String() string {
	return fmt.Sprintf("%s += %d, %s -= (%s)*(%d)", m.w1, m.d, m.w2, m.c.label, m.d)
}

func (m hf1820Move) listedIn(e hf1820FreePair) bool {
	if e.Wires != [2]string{m.w1, m.w2} || e.C != m.c.label {
		return false
	}
	for _, d := range e.D {
		if d == m.d {
			return true
		}
	}
	return false
}

// hf1820Moves: each pair in both orders (one order for c = 1 and -1, where the other is the same change), each coefficient, d = +1 and -1.
func hf1820Moves(pairs [][2]string, coefs []hf1820Coef) []hf1820Move {
	var ms []hf1820Move
	for _, p := range pairs {
		for _, c := range coefs {
			orders := [][2]string{p, {p[1], p[0]}}
			if c.label == "-1" || c.label == "2^0" {
				orders = orders[:1]
			}
			for _, o := range orders {
				for _, d := range []int{1, -1} {
					ms = append(ms, hf1820Move{o[0], o[1], c, d})
				}
			}
		}
	}
	return ms
}

// TestStory1820TheJointFreedomIsTheCommittedList: on the valid case, every public input held fixed, every compensating change of a criterion-3 pair over
// the coefficient set is refused, or it is listed in testdata/freedom.json with its reason; a listed change that the search tries and the
// circuit refuses is a stale entry and fails too.
//
// THE SPLIT (bounded because every mutation run of this package runs it inside go test's default 10 minutes). DEFAULT: 21 pairs (the 11 of
// the value equations and note hashes, 5 Path and 5 KPath levels) x 22 coefficients, both orders, d = +-1: 1,764 solves (by
// hf1820Moves' count), at about 30 ms a solve of this 57,872-constraint system on one task (an estimate: no solve is timed in this window)
// about 55 s of CPU, about 7 s on 8 workers. FULL (AGC_FREEDOM_FULL=1, the criterion's whole search: run it with -timeout 1h): 64 pairs (every
// Path and KPath level) x 131 coefficients: 33,280 solves, about 1,000 s of CPU, about 2 minutes on 8 workers.
func TestStory1820TheJointFreedomIsTheCommittedList(t *testing.T) {
	ccs, v := setup(t)
	full := os.Getenv("AGC_FREEDOM_FULL") == "1"
	fr := hf1820LoadFreedom(t)
	valid := &byName(t, v, "valid").W
	if ok, problem := hf1820Judge(ccs, valid.Assignment()); !ok {
		t.Fatalf("control: the valid case is refused: %v", problem)
	}
	wires := map[string]hf1820Wire{}
	for _, w := range hf1820Wires(t) {
		wires[w.Name] = w
	}
	pairs := hf1820Pairs(full)
	for _, p := range pairs {
		for _, n := range p {
			w, ok := wires[n]
			if !ok {
				t.Fatalf("the pair %v names no wire %s", p, n)
			}
			if w.Public {
				t.Fatalf("the pair %v moves the public input %s: public inputs are held fixed", p, n)
			}
		}
	}
	moves := hf1820Moves(pairs, hf1820Coefs(full, map[string]*big.Int{"K": num(valid.K)}))
	start := time.Now()
	res := hf1820Parallel(len(moves), func(i int) hf1820Verdict {
		m := moves[i]
		a := valid.Assignment()
		d := big.NewInt(int64(m.d))
		if err := hf1820AddTo(a, wires[m.w1], d); err != nil {
			return hf1820Verdict{problem: err.Error()}
		}
		if err := hf1820AddTo(a, wires[m.w2], new(big.Int).Neg(new(big.Int).Mul(m.c.c, d))); err != nil {
			return hf1820Verdict{problem: err.Error()}
		}
		ok, problem := hf1820Judge(ccs, a, solver.WithNbTasks(1))
		if problem != nil {
			return hf1820Verdict{problem: fmt.Sprintf("%v: %v", m, problem)}
		}
		return hf1820Verdict{accepted: ok}
	}, func(i int, why any) hf1820Verdict {
		return hf1820Verdict{problem: fmt.Sprintf("%v: panic %v", moves[i], why)}
	})

	accepted := 0
	for i, r := range res {
		if r.problem != "" {
			t.Error(r.problem)
		}
		if !r.accepted {
			continue
		}
		accepted++
		listed := false
		for _, e := range fr.Pairs {
			if moves[i].listedIn(e) {
				listed = true
				break
			}
		}
		if !listed {
			t.Errorf("ACCEPTED and not in freedom.json (an under-constraint until a reviewed commit lists it with its reason, R6): %v", moves[i])
		}
	}
	for _, e := range fr.Pairs {
		for _, d := range e.D {
			tried, ok := false, false
			for i, m := range moves {
				if m.w1 == e.Wires[0] && m.w2 == e.Wires[1] && m.c.label == e.C && m.d == d {
					tried, ok = true, res[i].accepted
				}
			}
			switch {
			case tried && !ok:
				t.Errorf("freedom.json lists %v (d=%d) but the circuit refuses it: a stale entry", e.Wires, d)
			case !tried && full:
				t.Errorf("freedom.json lists %v c=%s d=%d, which the full search does not try", e.Wires, e.C, d)
			case !tried:
				t.Logf("freedom.json lists %v c=%s d=%d, not tried in the default search (AGC_FREEDOM_FULL=1 tries it)", e.Wires, e.C, d)
			}
		}
	}
	mode := "default"
	if full {
		mode = "full"
	}
	t.Logf("%s search: %d pairs, %d changes tried, %d accepted, %.1f s on %d workers", mode, len(pairs), len(moves), accepted, time.Since(start).Seconds(), runtime.NumCPU())
}

// ---- criterion 5 (the Go half): every generated statement through the solver ------------------------------------------------------------

const (
	// hf1820CompletenessN is the number of statements criterion 5 fixes for the solver run (R2: FAIL below it).
	hf1820CompletenessN = 100000
	hf1820BuildGen      = "(cd circuits/plonk/vectors && cargo build --release --locked), then AGC_GEN_BIN=vectors/target/release/agc-plonk-vectors"
	// hf1820MaxRefusedFiles bounds the witness files written for refused statements (each is a finding, R6; the count is always recorded).
	hf1820MaxRefusedFiles = 50
)

// hf1820GenBin resolves AGC_GEN_BIN: as given (absolute, or relative to this package's directory, where go test runs), else relative to
// circuits/plonk (where the Verification commands run). A missing binary FAILS naming the build (R5).
func hf1820GenBin(t testing.TB) string {
	t.Helper()
	p := os.Getenv("AGC_GEN_BIN")
	tries := []string{p}
	if !filepath.IsAbs(p) {
		tries = append(tries, filepath.Join("..", p))
	}
	for _, c := range tries {
		if st, err := os.Stat(c); err == nil && !st.IsDir() {
			abs, err := filepath.Abs(c)
			if err != nil {
				t.Fatal(err)
			}
			return abs
		}
	}
	t.Fatalf("AGC_GEN_BIN=%q: no such file (tried %v). Build the generator: %s", p, tries, hf1820BuildGen)
	return ""
}

// hf1820GenLine is one stdout line of the generator: {"name": ..., "w": {the vector files' witness}}.
type hf1820GenLine struct {
	Name string  `json:"name"`
	W    Witness `json:"w"`
}

func hf1820DecodeLine(raw []byte) (*hf1820GenLine, error) {
	var l hf1820GenLine
	dec := json.NewDecoder(bytes.NewReader(raw))
	dec.DisallowUnknownFields()
	if err := dec.Decode(&l); err != nil {
		return nil, fmt.Errorf("a generator line that is not {name, w} in the vector files' fields: %v: %.200s", err, raw)
	}
	if l.Name == "" {
		return nil, fmt.Errorf("a generator line with no name: %.200s", raw)
	}
	return &l, nil
}

// hf1820GenSummary is the generator's stderr summary line.
type hf1820GenSummary struct {
	Circuit              string
	Seed                 uint64
	Count, Edges, Random int
}

var hf1820SummaryRe = regexp.MustCompile(`(?m)^gen: circuit=(\S+) seed=(\d+) count=(\d+) edges=(\d+) random=(\d+)$`)

// hf1820Gen runs the generator, hands each stdout line (a copy) to `each` in order on this goroutine, drains the rest after an error of
// `each`, and returns the number of lines read and the summary. A failed start, a nonzero exit, a missing summary, a summary whose count is
// not the lines read, or an error of `each` is an error.
func hf1820Gen(bin string, args []string, each func(raw []byte) error) (int, hf1820GenSummary, error) {
	var sum hf1820GenSummary
	cmd := exec.Command(bin, args...)
	var stderr bytes.Buffer
	cmd.Stderr = &stderr
	stdout, err := cmd.StdoutPipe()
	if err != nil {
		return 0, sum, err
	}
	if err := cmd.Start(); err != nil {
		return 0, sum, fmt.Errorf("%s %v: %w", bin, args, err)
	}
	sc := bufio.NewScanner(stdout)
	sc.Buffer(make([]byte, 0, 1<<20), 1<<24)
	n := 0
	var eachErr error
	for sc.Scan() {
		n++
		if eachErr == nil {
			eachErr = each(append([]byte(nil), sc.Bytes()...))
		}
	}
	scanErr := sc.Err()
	if scanErr != nil {
		// the scanner stopped early (a line over its limit): the generator may still be writing, and Wait would block on its full pipe
		_ = cmd.Process.Kill()
	}
	waitErr := cmd.Wait()
	switch {
	case scanErr != nil:
		return n, sum, fmt.Errorf("reading the generator's stdout: %w", scanErr)
	case waitErr != nil:
		return n, sum, fmt.Errorf("%s %v: %v; stderr: %.500s", bin, args, waitErr, stderr.String())
	}
	m := hf1820SummaryRe.FindStringSubmatch(stderr.String())
	if m == nil {
		return n, sum, fmt.Errorf("no summary line on the generator's stderr: %.500s", stderr.String())
	}
	sum.Circuit = m[1]
	sum.Seed, _ = strconv.ParseUint(m[2], 10, 64)
	sum.Count, _ = strconv.Atoi(m[3])
	sum.Edges, _ = strconv.Atoi(m[4])
	sum.Random, _ = strconv.Atoi(m[5])
	if eachErr != nil {
		return n, sum, eachErr
	}
	if sum.Count != n {
		return n, sum, fmt.Errorf("the generator says it wrote %d lines, %d were read", sum.Count, n)
	}
	return n, sum, nil
}

// hf1820RecordDir: AGC_RECORD_DIR, else testnet/results/story-18-20 of the repository (this package is circuits/plonk/payment).
func hf1820RecordDir() string {
	if d := os.Getenv("AGC_RECORD_DIR"); d != "" {
		return d
	}
	return filepath.Join("..", "..", "..", "testnet", "results", "story-18-20")
}

var hf1820Unsafe = regexp.MustCompile(`[^A-Za-z0-9_.-]`)

// hf1820Machine: the host name and the CPU model of /proc/cpuinfo.
func hf1820Machine() (host, cpu string) {
	host, _ = os.Hostname()
	if b, err := os.ReadFile("/proc/cpuinfo"); err == nil {
		for _, l := range strings.Split(string(b), "\n") {
			if strings.HasPrefix(l, "model name") {
				if i := strings.Index(l, ":"); i >= 0 {
					cpu = strings.TrimSpace(l[i+1:])
				}
				break
			}
		}
	}
	return host, cpu
}

func hf1820Git(args ...string) string {
	out, err := exec.Command("git", args...).Output()
	if err != nil {
		return "unknown (git " + strings.Join(args, " ") + ": " + err.Error() + ")"
	}
	return strings.TrimSpace(string(out))
}

// hf1820Record is completeness-<circuit>.json, written by the run itself (R2), never by hand.
type hf1820Record struct {
	Story           string   `json:"story"`
	Test            string   `json:"test"`
	Circuit         string   `json:"circuit"`
	Seed            uint64   `json:"seed"`
	Required        int      `json:"required"`
	Count           int      `json:"count"`
	Edges           int      `json:"edges"`
	Random          int      `json:"random"`
	Solved          int      `json:"solved"`
	Refused         int      `json:"refused"`
	RefusedNames    []string `json:"refused_names"`
	Generator       string   `json:"generator"`
	GeneratorSHA256 string   `json:"generator_sha256"`
	Commit          string   `json:"commit"`
	TreeDirty       bool     `json:"tree_dirty"`
	Machine         struct {
		Hostname string `json:"hostname"`
		CPU      string `json:"cpu"`
		CPUs     int    `json:"cpus"`
	} `json:"machine"`
	Started string  `json:"started"`
	Seconds float64 `json:"seconds"`
}

// TestStory1820CompletenessOverTheDomainThroughTheSolver: every statement of the Rust generator (`gen one`, its edge statements first, then
// seeded random ones; owed is phase1_math's by construction) is accepted by the compiled system, at least hf1820CompletenessN of them (R2),
// on runtime.NumCPU() workers; the run writes its record. AGC_GEN_SEED sets the seed (default 1820). AGC_COMPLETENESS_EDGES_ONLY=1 runs the
// edge statements alone, requires as many as the generator reports, and writes NO record (the cheap mode a mutant is killed in). A refused
// statement is a finding: its witness line is written to refused-one-<name>.json in the record directory (R6) and the test fails.
func TestStory1820CompletenessOverTheDomainThroughTheSolver(t *testing.T) {
	if os.Getenv("AGC_GEN_BIN") == "" {
		t.Skip("DW-2236: the completeness run needs the built generator: (cd circuits/plonk/vectors && cargo build --release --locked), then AGC_GEN_BIN=vectors/target/release/agc-plonk-vectors")
	}
	bin := hf1820GenBin(t)
	ccs, _ := setup(t)
	seed := uint64(hf1820GenSeed)
	if s := os.Getenv("AGC_GEN_SEED"); s != "" {
		n, err := strconv.ParseUint(s, 10, 64)
		if err != nil {
			t.Fatalf("AGC_GEN_SEED=%q is not a number below 2^64", s)
		}
		seed = n
	}
	edgesOnly := os.Getenv("AGC_COMPLETENESS_EDGES_ONLY") == "1"
	args := []string{"gen", hf1820Circuit, "--seed", strconv.FormatUint(seed, 10)}
	if edgesOnly {
		args = append(args, "--edges-only")
	} else {
		args = append(args, "--count", strconv.Itoa(hf1820CompletenessN))
	}
	dir := hf1820RecordDir()
	started := time.Now()

	type job struct {
		name string
		raw  []byte
		w    Witness
	}
	type verdict struct {
		name string
		raw  []byte
		err  error
	}
	jobs := make(chan job, 256)
	verdicts := make(chan verdict, 256)
	var wg sync.WaitGroup
	for k := 0; k < runtime.NumCPU(); k++ {
		wg.Add(1)
		go func() {
			defer wg.Done()
			for j := range jobs {
				err := func() (err error) {
					defer func() {
						if r := recover(); r != nil {
							err = fmt.Errorf("the witness cannot be assigned: %v", r)
						}
					}()
					return hf1820Solve(ccs, j.w.Assignment(), solver.WithNbTasks(1))
				}()
				if err == nil {
					verdicts <- verdict{name: j.name}
				} else {
					verdicts <- verdict{j.name, j.raw, err}
				}
			}
		}()
	}
	var solved, refused int
	var refusedNames, writeErrs []string
	collected := make(chan struct{})
	go func() {
		defer close(collected)
		for v := range verdicts {
			if v.err == nil {
				solved++
				continue
			}
			refused++
			if len(refusedNames) >= hf1820MaxRefusedFiles {
				continue
			}
			refusedNames = append(refusedNames, fmt.Sprintf("%s: %.300v", v.name, v.err))
			if err := os.MkdirAll(dir, 0o755); err != nil {
				writeErrs = append(writeErrs, err.Error())
				continue
			}
			f := filepath.Join(dir, "refused-"+hf1820Circuit+"-"+hf1820Unsafe.ReplaceAllString(v.name, "_")+".json")
			if err := os.WriteFile(f, append(v.raw, '\n'), 0o644); err != nil {
				writeErrs = append(writeErrs, err.Error())
			}
		}
	}()
	edges := 0
	n, sum, genErr := hf1820Gen(bin, args, func(raw []byte) error {
		l, err := hf1820DecodeLine(raw)
		if err != nil {
			return err
		}
		if strings.HasPrefix(l.Name, "edge:") {
			edges++
		}
		jobs <- job{l.Name, raw, l.W}
		return nil
	})
	close(jobs)
	wg.Wait()
	close(verdicts)
	<-collected
	seconds := time.Since(started).Seconds()

	if genErr != nil {
		t.Errorf("the generator: %v", genErr)
	}
	if sum.Circuit != hf1820Circuit || sum.Seed != seed || sum.Edges != edges {
		t.Errorf("the generator's summary %+v does not match circuit %s, seed %d and the %d edge lines read", sum, hf1820Circuit, seed, edges)
	}
	required := hf1820CompletenessN
	if edgesOnly {
		required = sum.Edges
		if required == 0 {
			t.Errorf("edges-only: the generator reports no edge statement")
		}
	}
	if solved < required {
		t.Errorf("%d statements solved, the criterion fixes at least %d (R2); %d lines read, %d refused", solved, required, n, refused)
	}
	for _, r := range refusedNames {
		t.Errorf("REFUSED, an honest statement the circuit cannot prove (a finding, R6; its witness is in %s): %s", dir, r)
	}
	if refused > len(refusedNames) {
		t.Errorf("and %d more refused (witness files are written for the first %d)", refused-len(refusedNames), hf1820MaxRefusedFiles)
	}
	for _, e := range writeErrs {
		t.Errorf("writing a refused witness: %s", e)
	}
	t.Logf("circuit %s seed %d: %d lines (%d edges), %d solved, %d refused, %.1f s on %d workers", hf1820Circuit, seed, n, edges, solved, refused, seconds, runtime.NumCPU())
	if edgesOnly {
		return // the cheap mode writes no record
	}

	var rec hf1820Record
	rec.Story, rec.Test, rec.Circuit = "18.20 criterion 5", "TestStory1820CompletenessOverTheDomainThroughTheSolver", hf1820Circuit
	rec.Seed, rec.Required, rec.Count, rec.Edges, rec.Random = seed, required, n, edges, n-edges
	rec.Solved, rec.Refused, rec.RefusedNames = solved, refused, refusedNames
	rec.Generator = bin
	if b, err := os.ReadFile(bin); err == nil {
		h := sha256.Sum256(b)
		rec.GeneratorSHA256 = hex.EncodeToString(h[:])
	} else {
		rec.GeneratorSHA256 = "unknown: " + err.Error()
	}
	rec.Commit = hf1820Git("rev-parse", "HEAD")
	rec.TreeDirty = hf1820Git("status", "--porcelain") != ""
	rec.Machine.Hostname, rec.Machine.CPU = hf1820Machine()
	rec.Machine.CPUs = runtime.NumCPU()
	rec.Started = started.UTC().Format(time.RFC3339)
	rec.Seconds = seconds
	out, err := json.MarshalIndent(rec, "", "  ")
	if err != nil {
		t.Fatal(err)
	}
	if err := os.MkdirAll(dir, 0o755); err != nil {
		t.Fatal(err)
	}
	path := filepath.Join(dir, "completeness-"+hf1820Circuit+".json")
	if err := os.WriteFile(path, append(out, '\n'), 0o644); err != nil {
		t.Fatal(err)
	}
	t.Logf("record: %s", path)
}
