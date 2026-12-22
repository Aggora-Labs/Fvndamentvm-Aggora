package payment2

import "testing"

// TestStory1726aNoCommitments: Compile() succeeds, and the system it returns has no commitment (it refuses one that has).
func TestStory1726aNoCommitments(t *testing.T) {
	ccs, err := Compile()
	if err != nil {
		t.Fatal(err)
	}
	if n := len(ccs.GetCommitments().CommitmentIndexes()); n != 0 {
		t.Fatalf("%d commitment(s)", n)
	}
}
