package payment

import (
	"fmt"
	"math/big"
	"reflect"
	"testing"

	"github.com/consensys/gnark-crypto/ecc"
)

// TestStory1726aCases runs every case of testdata/cases.json through the compiled constraint system, with the honest prover, and
// requires the verdict Rust expects. That a constraint is load-bearing is shown by ../mutants_v2.py, which names the case that must go red.
func TestStory1726aCases(t *testing.T) {
	ccs, v := setup(t)
	if len(v.Cases) < 100 {
		t.Fatalf("only %d cases: the vector file is incomplete", len(v.Cases))
	}
	for _, c := range v.Cases {
		c := c
		t.Run(c.Name, func(t *testing.T) {
			err := solve(t, ccs, &c.W)
			switch c.Expect {
			case "accept":
				if err != nil {
					t.Fatalf("expected the circuit to accept, got: %.300v", err)
				}
			case "refuse":
				if err == nil {
					t.Fatalf("expected the circuit to refuse (%s), but it accepted", c.Why)
				}
			default:
				t.Fatalf("unknown expectation %q", c.Expect)
			}
		})
	}
}

// TestStory1726aByteRange: a 'byte' of 256 packs like (previous byte + 1, this byte - 256 + 256); without the 8-bit range check a prover
// could present different bytes with the SAME digest. Each fold keeps the packed words, so only the range check can refuse it.
func TestStory1726aByteRange(t *testing.T) {
	ccs, v := setup(t)
	base := byName(t, v, "valid")
	if err := solve(t, ccs, &base.W); err != nil {
		t.Fatalf("the valid case is refused: %v", err)
	}
	for _, f := range []struct {
		name   string
		mutate func(a *Circuit)
	}{
		{"cipher0", func(a *Circuit) { a.Cipher0[10], a.Cipher0[11] = a.Cipher0[10].(int)-1, a.Cipher0[11].(int)+256 }},
		{"cipher1", func(a *Circuit) { a.Cipher1[10], a.Cipher1[11] = a.Cipher1[10].(int)-1, a.Cipher1[11].(int)+256 }},
		{"tag0", func(a *Circuit) { a.Cipher0[CtLen-1], a.Tag0[0] = a.Cipher0[CtLen-1].(int)-1, a.Tag0[0].(int)+256 }},
		{"tag1", func(a *Circuit) { a.Cipher1[CtLen-1], a.Tag1[0] = a.Cipher1[CtLen-1].(int)-1, a.Tag1[0].(int)+256 }},
		{"tag0_inside", func(a *Circuit) { a.Tag0[1], a.Tag0[2] = a.Tag0[1].(int)-1, a.Tag0[2].(int)+256 }},
		{"tag1_inside", func(a *Circuit) { a.Tag1[1], a.Tag1[2] = a.Tag1[1].(int)-1, a.Tag1[2].(int)+256 }},
	} {
		f := f
		t.Run(f.name, func(t *testing.T) {
			a := base.W.Assignment()
			f.mutate(a)
			if solveAssignment(t, ccs, a) == nil {
				t.Errorf("a byte of 256 that packs to the same digest was accepted")
			}
		})
	}
}

// TestStory1726aRemainderIsEnforcedByTheCircuitNotTheHint: `rem` comes from a hint, and a dishonest prover may use any. With the case's own
// owed fixed, the only remainder that makes the equation hold is num - owed*2^64 (mod p); for a wrong owed that is NEGATIVE, and only the
// 64-bit range check on `rem` refuses it.
func TestStory1726aRemainderIsEnforcedByTheCircuitNotTheHint(t *testing.T) {
	ccs, v := setup(t)
	p := ecc.BN254.ScalarField()
	force := func(c *Case) (restore func()) {
		owed := num(c.W.Owed)
		return SubstituteRemainderHint(func(amount, k *big.Int) *big.Int {
			n := new(big.Int).Sub(scale, k)
			n.Mul(n, amount).Add(n, scaleM1)
			n.Sub(n, new(big.Int).Mul(owed, scale))
			return n.Mod(n, p)
		})
	}
	valid := byName(t, v, "valid")
	restore := force(valid)
	err := solve(t, ccs, &valid.W)
	restore()
	if err != nil {
		t.Fatalf("control: the forced hint is honest for the honest owed, yet: %v", err)
	}
	for _, name := range []string{"overpaid_owed", "underpaid_owed", "owes_nothing_at_age_12"} {
		c := byName(t, v, name)
		restore := force(c)
		err := solve(t, ccs, &c.W)
		restore()
		if err == nil {
			t.Errorf("%s: a dishonest hint made the wrong owed pass: nothing range-checks the remainder", name)
		}
	}
}

// freeWires perturbs every variable of the valid assignment alone (+1, -1, +p/2) and returns the names of those with an accepted value.
func freeWires(t *testing.T, fresh func() *Circuit) []string {
	t.Helper()
	ccs, _ := setup(t)
	p := ecc.BN254.ScalarField()
	deltas := []*big.Int{big.NewInt(1), big.NewInt(-1), new(big.Int).Rsh(p, 1)}
	toBig := func(x any) *big.Int {
		switch v := x.(type) {
		case int:
			return big.NewInt(int64(v))
		case *big.Int:
			return new(big.Int).Set(v)
		}
		t.Fatalf("unhandled variable type %T", x)
		return nil
	}
	var free []string
	probe := func(name string, field func(a *Circuit) reflect.Value) {
		for _, d := range deltas {
			a := fresh()
			f := field(a)
			f.Set(reflect.ValueOf(new(big.Int).Add(toBig(f.Interface()), d)))
			if solveAssignment(t, ccs, a) == nil {
				free = append(free, name)
				return
			}
		}
	}
	typ := reflect.TypeOf(Circuit{})
	for i := 0; i < typ.NumField(); i++ {
		i, f := i, typ.Field(i)
		switch f.Type.Kind() {
		case reflect.Interface:
			probe(f.Name, func(a *Circuit) reflect.Value { return reflect.ValueOf(a).Elem().Field(i) })
		case reflect.Array:
			for j := 0; j < f.Type.Len(); j++ {
				j := j
				probe(fmt.Sprintf("%s[%d]", f.Name, j), func(a *Circuit) reflect.Value { return reflect.ValueOf(a).Elem().Field(i).Index(j) })
			}
		default:
			t.Fatalf("field %s of an unexpected kind", f.Name)
		}
	}
	return free
}

// TestStory1726aEverySingleWireIsPinned: only the city is free (it is the holder's choice, public, and only bounded). Anything else that
// accepts a single change is an under-constraint.
func TestStory1726aEverySingleWireIsPinned(t *testing.T) {
	ccs, v := setup(t)
	base := byName(t, v, "valid")
	if err := solve(t, ccs, &base.W); err != nil {
		t.Fatal(err)
	}
	if free := freeWires(t, base.W.Assignment); !reflect.DeepEqual(free, []string{"City"}) {
		t.Fatalf("variables with an accepted single change: %v, want City alone", free)
	}
}
