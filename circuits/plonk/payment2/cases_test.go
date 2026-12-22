package payment2

import "testing"

// TestStory1726aCases runs every case of testdata/cases2.json through the compiled constraint system, with the honest prover, and
// requires the verdict Rust expects. ../mutants2_v2.py names the case that must go red for each constraint.
func TestStory1726aCases(t *testing.T) {
	ccs, v := setup(t)
	if len(v.Cases) < 90 {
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
