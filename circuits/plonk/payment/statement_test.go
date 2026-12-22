package payment

import (
	"math/big"
	"reflect"
	"strings"
	"testing"
	"unicode"

	"github.com/consensys/gnark-crypto/ecc"
	"github.com/consensys/gnark-crypto/ecc/bn254/fr"
	"github.com/consensys/gnark/frontend"
)

// The criteria of Story 17.26a, one test each.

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

// TestStory1726aPublicInputsOrder: ten public inputs in the ruled order, no age and no k among them, and the witness vector carries the
// case's values in that order.
func TestStory1726aPublicInputsOrder(t *testing.T) {
	_, v := setup(t)
	want := []string{"root", "nullifier", "out0", "out1", "epoch", "city", "fee", "owed", "ct0", "ct1"}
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
	if v.Layout.Depth != TreeDepth || v.Layout.KDepth != KTreeDepth || v.Layout.Ct != CtLen || v.Layout.Tag != TagLen || v.Layout.Blob != BlobLen || BlobLen != 44 || BlobWords != 2 {
		t.Fatalf("the layout constants differ from the vectors': %+v", v.Layout)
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
	values := []string{w.Root, w.Nullifier, w.Out0, w.Out1, w.Epoch, w.City, w.Fee, w.Owed, w.Ct0, w.Ct1}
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

// TestStory1726aAFreeRInTheNullifierIsRefused: the nullifier's blinding is the wire that opens the commitment. A nullifier over any other
// value (a free one, an output's) is refused; so is today's nullifier without r. A mutant that frees the wire through a hint is what the
// forged answers are for (dishonest, main_test.go).
func TestStory1726aAFreeRInTheNullifierIsRefused(t *testing.T) {
	attackRefused(t, "free_r_in_the_nullifier", "r_plus_1_in_the_nullifier", "r_zero_in_the_nullifier", "nullifier_over_slot_0s_r", "nullifier_over_slot_1s_r")
	verdicts(t, "wrong_nullifier", "nullifier_of_the_old_statement_without_r", "nullifier_from_pk", "r_in_not_committed", "blindings_zero")
}

// TestStory1726aAChangeToAnotherKeyIsAccepted: neither output is bound to the spender's key and the slots have no roles.
func TestStory1726aAChangeToAnotherKeyIsAccepted(t *testing.T) {
	_, v := setup(t)
	own := byName(t, v, "valid").W.Pk1 // Rust's H(TAG_PK, sk): where the running circuit forces the change
	for _, name := range []string{"both_outputs_to_other_keys", "zero_value_output_to_a_key_nobody_holds"} {
		w := &byName(t, v, name).W
		if w.Sk != byName(t, v, "valid").W.Sk || w.Pk0 == own || w.Pk1 == own {
			t.Fatalf("%s must pay no output to the spender's own key", name)
		}
	}
	verdicts(t, "both_outputs_to_other_keys", "zero_value_output_to_a_key_nobody_holds", "both_outputs_to_the_spender", "outputs_in_either_order",
		"out0_to_a_key_other_than_the_witness", "out1_to_a_key_other_than_the_witness", "commitments_exchanged_in_the_statement")
}

// TestStory1726aTheTrailerHashIsBoundBySlotZero: strip, replace, add, flip. The trailer hash is bound by slot 0's digest and not by slot 1's.
func TestStory1726aTheTrailerHashIsBoundBySlotZero(t *testing.T) {
	ccs, v := setup(t)
	none, with := &byName(t, v, "valid").W, &byName(t, v, "handshake_trailer").W
	if none.TrailerHash == with.TrailerHash || none.Ct0 == with.Ct0 || none.Ct1 != with.Ct1 {
		t.Fatal("the two honest cases must differ in the trailer hash and slot 0's digest, and not in slot 1's")
	}
	verdicts(t, "valid", "handshake_trailer", "trailer_hash_p_minus_1", "trailer_hash_changed_to_a_handshake", "trailer_hash_plus_1",
		"trailer_hash_zero", "digest0_in_slot_1s_form", "digest1_in_slot_0s_form", "digests_exchanged")
	// the published digest of the OTHER trailer with this witness's hash, in both directions
	for _, pair := range [][2]*Witness{{none, with}, {with, none}} {
		a := pair[0].Assignment()
		a.Ct0 = num(pair[1].Ct0)
		if solveAssignment(t, ccs, a) == nil {
			t.Error("a statement with another trailer's digest was ACCEPTED")
		}
	}
}

// TestStory1726aTheAgeIsTheStampsAndTheTables: the private age is epoch - stamp, k is the table's entry for that very age, and owed is
// computed from that very k. None of the three can be changed alone (the attack cases are also what a freed wire is tried with).
func TestStory1726aTheAgeIsTheStampsAndTheTables(t *testing.T) {
	verdicts(t, "valid", "age_0_owes_nothing", "age_1", "age_7908", "age_7909", "age_7910", "age_8000", "age_8191", "worked_example_owes_58377194",
		"age_one_below", "age_one_above", "age_zero_claimed_stamp_kept", "note_from_the_future", "k_of_another_age", "k_plus_1", "k_minus_1",
		"k_is_the_scale_nothing_owed", "k_above_the_scale_zero_note", "k_is_p_minus_1_zero_note", "wrong_k_path", "k_path_of_another_age",
		"age_8192_has_no_leaf", "age_wraps_modulo_p", "stamp_wraps_modulo_p", "overpaid_owed", "underpaid_owed", "owes_nothing_at_age_12")
	attackRefused(t, "free_lookup_age_owes_nothing", "free_k_into_owed_owes_nothing")
}
