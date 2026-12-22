package payment

// The module's one copy of the sponge, the tree walk and the demurrage check against Rust (the constants: static_test.go).

import (
	"os"
	"strings"
	"testing"

	"github.com/consensys/gnark-crypto/ecc"
	"github.com/consensys/gnark/frontend"
	"github.com/consensys/gnark/test"
)

type pkProbe struct{ Sk, Out frontend.Variable }
type noteProbe struct{ Pk, Amount, R, Stamp, Out frontend.Variable }
type nodeProbe struct{ L, R, Out frontend.Variable }
type nullProbe struct{ Sk, C, R, Out frontend.Variable }
type slot0Probe struct {
	Ct     [CtLen]frontend.Variable
	Tag    [TagLen]frontend.Variable
	H, Out frontend.Variable
}
type slot1Probe struct {
	Ct  [CtLen]frontend.Variable
	Tag [TagLen]frontend.Variable
	Out frontend.Variable
}
type treeProbe struct {
	Leaf, Index, Root frontend.Variable
	Path              [TreeDepth]frontend.Variable
}
type owedProbe struct{ Amount, K, Owed frontend.Variable }

func (c *pkProbe) Define(a frontend.API) error { a.AssertIsEqual(hashPK(a, c.Sk), c.Out); return nil }
func (c *noteProbe) Define(a frontend.API) error {
	a.AssertIsEqual(hashNote(a, c.Pk, c.Amount, c.R, c.Stamp), c.Out)
	return nil
}
func (c *nodeProbe) Define(a frontend.API) error {
	a.AssertIsEqual(hashNode(a, c.L, c.R), c.Out)
	return nil
}
func (c *nullProbe) Define(a frontend.API) error {
	a.AssertIsEqual(hashNullifier(a, c.Sk, c.C, c.R), c.Out)
	return nil
}
func (c *slot0Probe) Define(a frontend.API) error {
	a.AssertIsEqual(HashCiphertext0(a, c.Ct[:], c.Tag[:], c.H), c.Out)
	return nil
}
func (c *slot1Probe) Define(a frontend.API) error {
	a.AssertIsEqual(HashCiphertext1(a, c.Ct[:], c.Tag[:]), c.Out)
	return nil
}
func (c *treeProbe) Define(a frontend.API) error {
	a.AssertIsEqual(merkleRoot(a, c.Leaf, c.Index, c.Path[:]), c.Root)
	return nil
}
func (c *owedProbe) Define(a frontend.API) error {
	owedHolds(a, c.Amount, c.K, c.Owed)
	return nil
}

func solves(circuit, assignment frontend.Circuit) bool {
	return test.IsSolved(circuit, assignment, ecc.BN254.ScalarField()) == nil
}

// TestStory1726aTheHashAndTreeGiveRustsAnswers: the sponge (every role: pk, note, node, nullifier, both digests, each byte bound) and the
// tree walk (the path convention and the empty chain) give the values Rust computed.
func TestStory1726aTheHashAndTreeGiveRustsAnswers(t *testing.T) {
	_, v := setup(t)
	n := map[string]int{}
	for _, h := range v.HashVectors {
		n[h.Role]++
		switch h.Role {
		case "pk":
			if !solves(&pkProbe{}, &pkProbe{Sk: num(h.In[0]), Out: num(h.Out)}) {
				t.Errorf("pk(%v) does not match Rust", h.In)
			}
			if solves(&pkProbe{}, &pkProbe{Sk: num(h.In[0]), Out: plus(num(h.Out), 1)}) {
				t.Errorf("pk accepted a wrong output")
			}
		case "note":
			if !solves(&noteProbe{}, &noteProbe{Pk: num(h.In[0]), Amount: num(h.In[1]), R: num(h.In[2]), Stamp: num(h.In[3]), Out: num(h.Out)}) {
				t.Errorf("note(%v) does not match Rust", h.In)
			}
			if solves(&noteProbe{}, &noteProbe{Pk: num(h.In[0]), Amount: num(h.In[1]), R: num(h.In[2]), Stamp: num(h.In[3]), Out: plus(num(h.Out), 1)}) {
				t.Errorf("note accepted a wrong output")
			}
		case "node":
			if !solves(&nodeProbe{}, &nodeProbe{L: num(h.In[0]), R: num(h.In[1]), Out: num(h.Out)}) {
				t.Errorf("node(%v) does not match Rust", h.In)
			}
		case "nullifier":
			if !solves(&nullProbe{}, &nullProbe{Sk: num(h.In[0]), C: num(h.In[1]), R: num(h.In[2]), Out: num(h.Out)}) {
				t.Errorf("nullifier(%v) does not match Rust", h.In)
			}
		default:
			t.Fatalf("unknown role %q", h.Role)
		}
	}
	outs := map[string]bool{}
	for _, d := range v.DigestVectors {
		ct, tag := bytesOf(d.Ct, CtLen), bytesOf(d.Tag, TagLen)
		outs[d.Out] = true
		n["digest"]++
		var ok bool
		if d.Slot == 0 {
			a := &slot0Probe{H: num(d.H), Out: num(d.Out)}
			for i := range ct {
				a.Ct[i] = int(ct[i])
			}
			for i := range tag {
				a.Tag[i] = int(tag[i])
			}
			ok = solves(&slot0Probe{}, a)
		} else {
			a := &slot1Probe{Out: num(d.Out)}
			for i := range ct {
				a.Ct[i] = int(ct[i])
			}
			for i := range tag {
				a.Tag[i] = int(tag[i])
			}
			ok = solves(&slot1Probe{}, a)
		}
		if !ok {
			t.Errorf("slot %d digest of %s %s does not match Rust", d.Slot, d.Ct, d.Tag)
		}
	}
	// two slots, the base and one flip per byte of the 44: every one a different digest
	if n["pk"] < 3 || n["note"] < 3 || n["node"] < 3 || n["nullifier"] < 3 || n["digest"] < 2*(BlobLen+1) || len(outs) != n["digest"] {
		t.Fatalf("too few or repeating vectors: %v, %d distinct digests", n, len(outs))
	}
	cv := v.Tree.Convention
	mk := func(leaf, index, root string, path []string) *treeProbe {
		a := &treeProbe{Leaf: num(leaf), Index: num(index), Root: num(root)}
		for i := range path {
			a.Path[i] = num(path[i])
		}
		return a
	}
	if len(cv.Path) != TreeDepth || len(v.Tree.EmptyChain) != TreeDepth {
		t.Fatalf("the tree vectors are not of depth %d", TreeDepth)
	}
	if !solves(&treeProbe{}, mk(cv.Leaf, cv.Index, cv.Root, cv.Path)) {
		t.Error("the copied path convention differs from Rust's")
	}
	empty := append([]string{"0"}, v.Tree.EmptyChain[:TreeDepth-1]...)
	if !solves(&treeProbe{}, mk("0", "0", v.Tree.EmptyChain[TreeDepth-1], empty)) {
		t.Error("the empty-tree chain differs from Rust's")
	}
}

// TestStory1726aTheOwedRuleRefusesAKAboveTheScale: owedHolds alone, without the lookup that pins k in the circuit: a note of 0 owes 0
// at any k up to 2^64, and a k above it is refused by the copied bound.
func TestStory1726aTheOwedRuleRefusesAKAboveTheScale(t *testing.T) {
	_, v := setup(t)
	w := &byName(t, v, "valid").W
	if !solves(&owedProbe{}, &owedProbe{Amount: num(w.Amount), K: num(w.K), Owed: num(w.Owed)}) {
		t.Fatal("the valid case's owed is refused")
	}
	if !solves(&owedProbe{}, &owedProbe{Amount: 0, K: scale, Owed: 0}) {
		t.Fatal("k = 2^64 is refused")
	}
	for _, k := range []string{"0x10000000000000001", "0x20000000000000000"} {
		if solves(&owedProbe{}, &owedProbe{Amount: 0, K: num(k), Owed: 0}) {
			t.Errorf("k = %s, above the scale, was ACCEPTED", k)
		}
	}
}

// TestStory247aTheNullifierKnownAnswerEqualsRusts (D-909 section 2 item 2): the nullifier is H(TAG_NULLIFIER, sk, commitment, r), and its known answer
// for (8, 9, 10) is the one Rust computed (poseidon2's `story_24_7a_the_nullifier_known_answer_is_equal_in_poseidon2_and_the_go_vector`, the vector file
// and circuits/plonk/REGISTRY.md hold the same literal). The circuit gives it, refuses another output, and treats `r` as an input: a different r is another
// answer. The wallet's `hash.rs` and the node's `chain_storage/poseidon2.rs` carry the literal when Story 24.7a's P5 and P4 move their code (the four-way
// test is the wallet's `story_24_7a_the_nullifier_known_answer_is_equal_in_poseidon2_the_wallet_and_the_node`).
func TestStory247aTheNullifierKnownAnswerEqualsRusts(t *testing.T) {
	const want = "0x0add4e501f577f660ad4dd582597709fdb66b5e0b84db258b5796034fe336aec"
	const old = "0x1fef91b96c1ec9c8b325cb087a1cee5db13377d4a45b42ceca100d98cb358ecf" // nullifier(8, 9) of the removed statement
	if !solves(&nullProbe{}, &nullProbe{Sk: 8, C: 9, R: 10, Out: num(want)}) {
		t.Fatal("the circuit's nullifier(8, 9, 10) is not Rust's")
	}
	if solves(&nullProbe{}, &nullProbe{Sk: 8, C: 9, R: 10, Out: plus(num(want), 1)}) {
		t.Error("a wrong nullifier was accepted")
	}
	if solves(&nullProbe{}, &nullProbe{Sk: 8, C: 9, R: 11, Out: num(want)}) || solves(&nullProbe{}, &nullProbe{Sk: 8, C: 9, R: 0, Out: num(want)}) {
		t.Error("the nullifier does not depend on r")
	}
	if solves(&nullProbe{}, &nullProbe{Sk: 8, C: 9, R: 10, Out: num(old)}) {
		t.Error("the removed statement's answer is accepted as a nullifier")
	}
	_, v := setup(t)
	found := false
	for _, h := range v.HashVectors {
		if h.Role == "nullifier" && len(h.In) == 3 && num(h.In[0]).Int64() == 8 && num(h.In[1]).Int64() == 9 && num(h.In[2]).Int64() == 10 {
			found = h.Out == want
		}
	}
	if !found {
		t.Error("the Rust vector file has no nullifier(8, 9, 10) with this answer")
	}
	reg, err := os.ReadFile("../REGISTRY.md")
	if err != nil {
		t.Fatal(err)
	}
	if !strings.Contains(string(reg), "nullifier(8, 9, 10)        = "+want) {
		t.Error("REGISTRY.md does not carry the known answer")
	}
}
