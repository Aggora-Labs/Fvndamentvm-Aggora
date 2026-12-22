package payment2

import (
	"testing"

	"github.com/consensys/gnark-crypto/ecc"
)

// TestStory1726aBudgets: the stop rule of Story 17.26a, two inputs: constraints plus public inputs at most 2^17, so the domain and the
// powers of tau are the running circuit's.
func TestStory1726aBudgets(t *testing.T) {
	ccs, _ := setup(t)
	n, public := ccs.GetNbConstraints(), ccs.GetNbPublicVariables()
	domain := int(ecc.NextPowerOfTwo(uint64(n + public)))
	t.Logf("two inputs: %d constraints + %d public = %d of %d (margin %d); domain %d, powers %d", n, public, n+public, 1<<17, 1<<17-n-public, domain, domain+3)
	if public != PublicInputs {
		t.Fatalf("%d public inputs, want %d", public, PublicInputs)
	}
	if n+public > 1<<17 {
		t.Fatalf("STOP: %d + %d is above 131,072", n, public)
	}
	if domain+3 != Powers {
		t.Fatalf("the circuit needs %d powers of tau, %d are registered", domain+3, Powers)
	}
}
