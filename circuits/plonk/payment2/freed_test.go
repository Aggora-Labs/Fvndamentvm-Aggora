package payment2

import (
	"strings"
	"testing"
)

// TestStory247cEveryFreedWireIsRefused (D-909 1(a)): every `freed_` case of the vector file, each its own subtest, is refused also by the
// prover who forges what its freed wire would have to hold. The vector file is the list, so the Rust table and this test cannot drift. The
// circuit has no freed wire; ../mutants2_v2.py makes one per site and requires exactly that site's subtests to go red. The honest case is
// the control.
func TestStory247cEveryFreedWireIsRefused(t *testing.T) {
	ccs, v := setup(t)
	if err := solve(t, ccs, &byName(t, v, "valid").W); err != nil {
		t.Fatalf("control: the valid case is refused: %.300v", err)
	}
	freed := 0
	for i := range v.Cases {
		if strings.HasPrefix(v.Cases[i].Name, "freed_") {
			freed++
			refusedUnderForgery(t, ccs, &v.Cases[i])
		}
	}
	if freed < 70 {
		t.Fatalf("only %d freed-wire cases: the vector file is incomplete", freed)
	}
}
