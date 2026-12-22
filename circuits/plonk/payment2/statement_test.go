package payment2

import (
	"math/big"
	"reflect"
	"strings"
	"testing"
	"unicode"

	"agc.local/plonk/payment"
	"github.com/consensys/gnark-crypto/ecc"
	"github.com/consensys/gnark-crypto/ecc/bn254/fr"
	"github.com/consensys/gnark/frontend"
)

// The criteria of Story 17.26a for two inputs.

func snake(s string) string {
	var o []rune
	for i, r := range s {
		if unicode.IsUpper(r) && i > 0 {
			o = append(o, '_')
		}
		o = append(o, unicode.ToLower(r))
	}
	return string(o)
}

// TestStory1726aPublicInputsOrder: thirteen public inputs in the ruled order, no age and no k among them.
func TestStory1726aPublicInputsOrder(t *testing.T) {
	_, v := setup(t)
	want := []string{"root", "nf_a", "nf_b", "out0", "out1", "epoch", "city_a", "owed_a", "city_b", "owed_b", "fee", "ct0", "ct1"}
	typ := reflect.TypeOf(Circuit{})
	var names []string
	for i := 0; i < typ.NumField(); i++ {
		if strings.Contains(typ.Field(i).Tag.Get("gnark"), "public") {
			names = append(names, snake(typ.Field(i).Name))
		}
	}
	if !reflect.DeepEqual(names, want) || !reflect.DeepEqual(v.Layout.PublicInputs, want) || len(want) != PublicInputs {
		t.Fatalf("public fields %v, the vectors say %v, want %v", names, v.Layout.PublicInputs, want)
	}
	w := &byName(t, v, "valid").W
	full, err := frontend.NewWitness(w.Assignment(), ecc.BN254.ScalarField())
	if err != nil {
		t.Fatal(err)
	}
	pub, err := full.Public()
	if err != nil {
		t.Fatal(err)
	}
	vec := pub.Vector().(fr.Vector)
	values := []string{w.Root, w.NfA, w.NfB, w.Out0, w.Out1, w.Epoch, w.CityA, w.OwedA, w.CityB, w.OwedB, w.Fee, w.Ct0, w.Ct1}
	if len(vec) != PublicInputs {
		t.Fatalf("%d public inputs", len(vec))
	}
	for i := range vec {
		var got big.Int
		vec[i].BigInt(&got)
		if got.Cmp(num(values[i])) != 0 {
			t.Errorf("public input %d should be %s", i+1, want[i])
		}
	}
}

// TestStory1726aTheSecondInputCannotUseTheFirstsR: each input's nullifier is over its OWN commitment's blinding. A nullifier over the other
// input's r, or any other value, is a second nullifier for one note.
func TestStory1726aTheSecondInputCannotUseTheFirstsR(t *testing.T) {
	attackRefused(t, "nullifier_b_over_input_as_r", "nullifier_a_over_input_bs_r")
}

// TestStory1726aAFreeRInTheNullifierIsRefused: neither input's nullifier takes a free blinding.
func TestStory1726aAFreeRInTheNullifierIsRefused(t *testing.T) {
	attackRefused(t, "free_r_in_nullifier_a", "free_r_in_nullifier_b")
	verdicts(t, "wrong_nullifier_a", "wrong_nullifier_b", "nullifier_a_without_r", "nullifier_b_without_r")
}

// TestStory1726aAChangeToAnotherKeyIsAccepted: neither output is bound to the spender's key and the slots have no roles.
func TestStory1726aAChangeToAnotherKeyIsAccepted(t *testing.T) {
	verdicts(t, "both_outputs_to_other_keys", "outputs_in_either_order", "commitments_exchanged_in_the_statement", "values_exchanged_commitments_kept")
}

// TestStory1726aTheTrailerHashIsBoundBySlotZero: the two-input circuit binds it as the one-input one does.
func TestStory1726aTheTrailerHashIsBoundBySlotZero(t *testing.T) {
	verdicts(t, "valid", "handshake_trailer", "trailer_hash_changed_to_a_handshake", "trailer_hash_plus_1", "digest0_in_slot_1s_form",
		"digest1_in_slot_0s_form", "digests_exchanged")
}

// TestStory1726aTheAgeIsTheStampsAndTheTables: each input has its own age, k and owed, and cannot borrow the other's.
func TestStory1726aTheAgeIsTheStampsAndTheTables(t *testing.T) {
	names := []string{"valid", "same_age_same_city", "one_input_at_age_zero", "ages_at_the_ends_of_the_table", "tuples_exchanged_between_the_inputs", "owed_exchanged_only", "epoch_above_u32"}
	for _, side := range []string{"a", "b"} {
		names = append(names, "age_"+side+"_one_below", "age_"+side+"_one_above", "k_"+side+"_of_another_age", "k_"+side+"_plus_1",
			"wrong_k_path_"+side, "owed_"+side+"_plus_1", "owed_"+side+"_minus_1", "age_"+side+"_wraps_modulo_p", "stamp_"+side+"_wraps_modulo_p",
			"k_"+side+"_above_the_scale_zero_note")
	}
	verdicts(t, names...)
	attackRefused(t, "free_lookup_age_a_owes_nothing", "free_lookup_age_b_owes_nothing", "free_k_a_into_owed_owes_nothing",
		"free_k_b_into_owed_owes_nothing", "lookup_b_fed_input_as_age_and_k")
}

// TestStory1726aTheTwoInputsAreTwoNotes: one note, or one commitment twice, is refused.
func TestStory1726aTheTwoInputsAreTwoNotes(t *testing.T) {
	verdicts(t, "the_same_note_twice", "equal_commitments_at_different_indices", "different_nullifiers_equal_indices", "nullifier_b_published_equal_to_a")
}

// TestStory1726aByteRange: the packing folds of ../payment, in this circuit.
func TestStory1726aByteRange(t *testing.T) {
	ccs, v := setup(t)
	base := byName(t, v, "valid")
	// control: without it every refusal below could be the base case's own
	if solveAssignment(t, ccs, base.W.Assignment()) != nil {
		t.Fatal("the valid case is refused")
	}
	for _, f := range []struct {
		name   string
		mutate func(a *Circuit)
	}{
		{"cipher0", func(a *Circuit) { a.Cipher0[10], a.Cipher0[11] = a.Cipher0[10].(int)-1, a.Cipher0[11].(int)+256 }},
		{"cipher1", func(a *Circuit) { a.Cipher1[10], a.Cipher1[11] = a.Cipher1[10].(int)-1, a.Cipher1[11].(int)+256 }},
		{"tag0", func(a *Circuit) { a.Cipher0[CtLen-1], a.Tag0[0] = a.Cipher0[CtLen-1].(int)-1, a.Tag0[0].(int)+256 }},
		{"tag1", func(a *Circuit) { a.Cipher1[CtLen-1], a.Tag1[0] = a.Cipher1[CtLen-1].(int)-1, a.Tag1[0].(int)+256 }},
	} {
		a := base.W.Assignment()
		f.mutate(a)
		if solveAssignment(t, ccs, a) == nil {
			t.Errorf("%s: a byte of 256 that packs to the same digest was accepted", f.name)
		}
	}
}

// TestStory1726aTheRemainderIsEnforcedByTheCircuit: each input's remainder comes from the same untrusted hint; a hint forced to make a
// wrong owed balance is refused by the range check on the remainder.
func TestStory1726aTheRemainderIsEnforcedByTheCircuit(t *testing.T) {
	ccs, v := setup(t)
	p := ecc.BN254.ScalarField()
	scale := new(big.Int).Lsh(big.NewInt(1), 64)
	for _, tc := range []struct{ name, amount, owed string }{
		{"owed_a_plus_1", "a", ""}, {"owed_a_minus_1", "a", ""}, {"owed_b_plus_1", "b", ""}, {"owed_b_minus_1", "b", ""},
	} {
		c := byName(t, v, tc.name)
		amount, owed, k := num(c.W.AmountA), num(c.W.OwedA), num(c.W.KA)
		if tc.amount == "b" {
			amount, owed, k = num(c.W.AmountB), num(c.W.OwedB), num(c.W.KB)
		}
		restore := payment.SubstituteRemainderHint(func(am, kk *big.Int) *big.Int {
			n := new(big.Int).Sub(scale, kk)
			n.Mul(n, am).Add(n, new(big.Int).Sub(scale, big.NewInt(1)))
			if am.Cmp(amount) == 0 && kk.Cmp(k) == 0 {
				n.Sub(n, new(big.Int).Mul(owed, scale))
				return n.Mod(n, p)
			}
			return n.Mod(n, scale)
		})
		err := solve(t, ccs, &c.W)
		restore()
		if err == nil {
			t.Errorf("%s: a dishonest hint made the wrong owed pass", tc.name)
		}
	}
}

// TestStory1726aTheOwedSplitIsRefused (the attack of F-14.10-J-1, DW-1023): without the 64-bit checks on OwedA and OwedB each demurrage
// equation has a solution for ANY remainder, as a huge field element, and conservation fixes only the SUM. A prover who splits the two
// remainders differently publishes a huge owed_a and a "negative" owed_b. Both are credited to cities, so the two range checks are load-bearing.
func TestStory1726aTheOwedSplitIsRefused(t *testing.T) {
	ccs, v := setup(t)
	w := &byName(t, v, "valid").W
	if err := solve(t, ccs, w); err != nil {
		t.Fatal(err)
	}
	p := ecc.BN254.ScalarField()
	two64 := new(big.Int).Lsh(big.NewInt(1), 64)
	top := new(big.Int).Sub(two64, big.NewInt(1))
	lhs := func(amount, k *big.Int) *big.Int {
		n := new(big.Int).Sub(two64, k)
		return n.Mul(n, amount).Add(n, top)
	}
	la, lb := lhs(num(w.AmountA), num(w.KA)), lhs(num(w.AmountB), num(w.KB))
	remA, remB := new(big.Int).Mod(la, two64), new(big.Int).Mod(lb, two64)
	// one unit moved from one remainder to the other, whichever way both stay in [0, 2^64)
	step := big.NewInt(1)
	if remA.Cmp(top) == 0 || remB.Sign() == 0 {
		step = big.NewInt(-1)
	}
	forgedA, forgedB := new(big.Int).Add(remA, step), new(big.Int).Sub(remB, step)
	for _, r := range []*big.Int{forgedA, forgedB} {
		if r.Sign() < 0 || r.Cmp(top) > 0 {
			t.Fatal("this case's remainders cannot be split another way: choose another case")
		}
	}
	inv := new(big.Int).ModInverse(two64, p)
	owedA := new(big.Int).Mod(new(big.Int).Mul(new(big.Int).Sub(la, forgedA), inv), p)
	sum := new(big.Int).Add(num(w.OwedA), num(w.OwedB))
	owedB := new(big.Int).Mod(new(big.Int).Sub(sum, owedA), p)
	if owedA.Cmp(top) <= 0 {
		t.Fatal("degenerate: the forged owed_a is a u64")
	}
	restore := payment.SubstituteRemainderHint(func(amount, k *big.Int) *big.Int {
		if amount.Cmp(num(w.AmountA)) == 0 && k.Cmp(num(w.KA)) == 0 {
			return forgedA
		}
		return forgedB
	})
	defer restore()
	a := w.Assignment()
	a.OwedA, a.OwedB = owedA, owedB
	if solveAssignment(t, ccs, a) == nil {
		t.Fatal("a huge owed_a and a negative owed_b satisfy the circuit")
	}
}

// TestStory1726aEverySingleWireIsPinned: only the two cities are free.
func TestStory1726aEverySingleWireIsPinned(t *testing.T) {
	ccs, v := setup(t)
	base := byName(t, v, "valid")
	p := ecc.BN254.ScalarField()
	deltas := []*big.Int{big.NewInt(1), big.NewInt(-1), new(big.Int).Rsh(p, 1)}
	toBig := func(x any) *big.Int {
		switch n := x.(type) {
		case int:
			return big.NewInt(int64(n))
		case *big.Int:
			return new(big.Int).Set(n)
		}
		t.Fatalf("unhandled variable type %T", x)
		return nil
	}
	var free []string
	typ := reflect.TypeOf(Circuit{})
	for i := 0; i < typ.NumField(); i++ {
		f := typ.Field(i)
		count := 1
		if f.Type.Kind() == reflect.Array {
			count = f.Type.Len()
		}
		for j := 0; j < count; j++ {
			for _, d := range deltas {
				a := base.W.Assignment()
				x := reflect.ValueOf(a).Elem().Field(i)
				if f.Type.Kind() == reflect.Array {
					x = x.Index(j)
				}
				x.Set(reflect.ValueOf(new(big.Int).Add(toBig(x.Interface()), d)))
				if solveAssignment(t, ccs, a) == nil {
					free = append(free, f.Name)
					break
				}
			}
		}
	}
	if !reflect.DeepEqual(free, []string{"CityA", "CityB"}) {
		t.Fatalf("variables with an accepted single change: %v, want the two cities alone", free)
	}
}
