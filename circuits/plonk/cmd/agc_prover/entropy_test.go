package main

import (
	"bytes"
	"crypto/rand"
	"encoding/binary"
	"errors"
	"io"
	"math/big"
	"sync"
	"sync/atomic"
	"testing"

	"github.com/consensys/gnark-crypto/ecc"
	kzgbn "github.com/consensys/gnark-crypto/ecc/bn254/kzg"
	"github.com/consensys/gnark/backend/plonk"
	"github.com/consensys/gnark/backend/witness"
	"github.com/consensys/gnark/constraint"
	"github.com/consensys/gnark/frontend"
	"github.com/consensys/gnark/frontend/cs/scs"

	"agc.local/plonk/keys"
	"agc.local/plonk/payment"
	"agc.local/plonk/payment2"
	"agc.local/plonk/srs"
)

// DW-825. gnark's prover draws its blinding scalars with `SetRandom()` and in two places (prove.go:337-338 and :1402) DROPS the returned error, leaving the scalar
// at zero: a failed entropy read would yield a proof with no blinding, which is a valid proof but not zero-knowledge. The guard is in agc_prover, not in the
// vendored tree (an edit there moves PLONK_VENDOR_TREE_SHA256): every read of crypto/rand.Reader during the prove step goes through a wrapper that records a
// failure, and the step then refuses with `entropy_failed` and an EMPTY reply.

// toy is a tiny circuit with one public input; it has the same proof shape as the payment circuits (no commitments), which unframe requires.
type toy struct {
	X, Y frontend.Variable
	Z    frontend.Variable `gnark:",public"`
}

func (c *toy) Define(api frontend.API) error {
	api.AssertIsEqual(api.Mul(c.X, c.Y), c.Z)
	return nil
}

// toySetup builds a proving key from a THROWAWAY, test-only KZG SRS (a fixed alpha, published here): never a real key and never the Ignition setup.
func toySetup(t *testing.T) (constraint.ConstraintSystem, plonk.ProvingKey, witness.Witness, witness.Witness) {
	t.Helper()
	ccs, err := frontend.Compile(ecc.BN254.ScalarField(), scs.NewBuilder, &toy{})
	if err != nil {
		t.Fatal(err)
	}
	size := uint64(1)
	for size < uint64(ccs.GetNbConstraints()+ccs.GetNbPublicVariables()) {
		size <<= 1
	}
	canon, err := kzgbn.NewSRS(size+3, big.NewInt(1234567))
	if err != nil {
		t.Fatal(err)
	}
	lag, err := kzgbn.NewSRS(size, big.NewInt(1234567))
	if err != nil {
		t.Fatal(err)
	}
	lagrange, err := kzgbn.ToLagrangeG1(lag.Pk.G1[:size])
	if err != nil {
		t.Fatal(err)
	}
	lag.Pk.G1 = lagrange
	pk, _, err := plonk.Setup(ccs, canon, lag)
	if err != nil {
		t.Fatal(err)
	}
	full, err := frontend.NewWitness(&toy{X: 3, Y: 5, Z: 15}, ecc.BN254.ScalarField())
	if err != nil {
		t.Fatal(err)
	}
	pub, err := full.Public()
	if err != nil {
		t.Fatal(err)
	}
	return ccs, pk, full, pub
}

// failingReader fails every read after `ok` bytes have been served (0: the very first read fails).
var realReader = rand.Reader

type failingReader struct {
	mu    sync.Mutex
	ok    int
	reads int
}

func (f *failingReader) Read(p []byte) (int, error) {
	f.mu.Lock()
	f.reads++
	serve := f.ok >= len(p)
	if serve {
		f.ok -= len(p)
	}
	f.mu.Unlock()
	if serve {
		return realReader.Read(p)
	}
	return 0, errors.New("entropy source unavailable")
}

// oneFailingRead serves every read from the real source except the n-th (1-based, counted across goroutines), which fails; n = 0 only counts.
type oneFailingRead struct {
	n     int64
	reads atomic.Int64
	fired atomic.Bool
}

func (o *oneFailingRead) Read(p []byte) (int, error) {
	if o.reads.Add(1) == o.n {
		o.fired.Store(true)
		return 0, errors.New("entropy source unavailable")
	}
	return realReader.Read(p)
}

func withReader(t *testing.T, r io.Reader) {
	t.Helper()
	old := rand.Reader
	rand.Reader = r
	t.Cleanup(func() { rand.Reader = old })
}

func TestAFailedEntropyReadRefusesAndTheReplyIsEmpty(t *testing.T) {
	ccs, pk, full, pub := toySetup(t)

	// Control: a working reader proves, and the reply is the framed 512 B proof.
	reply, refusal := proveReply(ccs, pk, full, pub, 1)
	if refusal != "" || len(reply) != 4+proofLen+4+32 {
		t.Fatalf("a working entropy source: refusal %q, %d reply bytes", refusal, len(reply))
	}

	// Every read fails, and one read fails only after the first few succeeded: both must refuse, with an empty reply.
	for name, fr := range map[string]*failingReader{"the first read fails": {ok: 0}, "a later read fails": {ok: 64}} {
		withReader(t, fr)
		reply, refusal := proveReply(ccs, pk, full, pub, 1)
		if refusal != "entropy_failed" || len(reply) != 0 {
			t.Errorf("%s: refusal %q with a %d-byte reply (want entropy_failed and an empty reply)", name, refusal, len(reply))
		}
		if fr.reads == 0 {
			t.Errorf("%s: the prover never read the substituted source", name)
		}
	}
}

func TestTheGuardIsRestoredAndTheRefusalHasItsOwnCode(t *testing.T) {
	ccs, pk, full, pub := toySetup(t)
	failing := &failingReader{}
	withReader(t, failing)
	proveReply(ccs, pk, full, pub, 1)
	if rand.Reader != io.Reader(failing) {
		t.Fatal("the prove step left its wrapper installed in crypto/rand.Reader")
	}
	if c, ok := errorCodes["entropy_failed"]; !ok || c == 0 {
		t.Fatal("entropy_failed has no exit code")
	}
}

// Every draw site, one at a time: the prove step (with the statistical mode ON, which adds the quotient shards' two draws, prove.go:336-338, whose errors gnark also
// drops) is run with exactly one read failing, once for each read position. Every one of them must refuse with an empty reply. A draw is re-sampled when the
// candidate is not below the modulus, about 3 times in 10, so the number of reads differs from run to run. DW-1301: the sweep once took its length from ONE counting
// run and asked that 3/4 of the positions fire, which a long counting run made fail by chance. Now: several counting runs give the shortest and the longest count;
// EVERY position up to the shortest must have fired (a run that ends before the n-th read has nothing to fail, so that position is run again, a bounded number of
// times); the positions above it, up to the longest, are run once, and one that fires must refuse too.
func TestEveryDrawOfTheProveStepIsGuardedOneFailureAtATime(t *testing.T) {
	ccs, pk, full, pub := toySetup(t)
	const countingRuns, maxTries = 8, 40
	var shortest, longest int64
	for i := 0; i < countingRuns; i++ {
		count := &oneFailingRead{}
		withReader(t, count)
		if _, refusal := proveReply(ccs, pk, full, pub, 1); refusal != "" {
			t.Fatalf("the counting run refused: %q", refusal)
		}
		reads := count.reads.Load()
		if reads < 11 {
			t.Fatalf("only %d reads in a proof: fewer than the statistical mode's 11 draws", reads)
		}
		if i == 0 || reads < shortest {
			shortest = reads
		}
		if reads > longest {
			longest = reads
		}
	}
	for n := int64(1); n <= longest; n++ {
		fired := false
		for try := 0; try < maxTries && !fired; try++ {
			o := &oneFailingRead{n: n}
			withReader(t, o)
			reply, refusal := proveReply(ccs, pk, full, pub, 1)
			fired = o.fired.Load()
			if fired && (refusal != "entropy_failed" || len(reply) != 0) {
				t.Errorf("read %d (a proof read %d to %d times) fails: refusal %q, %d-byte reply", n, shortest, longest, refusal, len(reply))
			}
			if n > shortest {
				break
			}
		}
		if !fired && n <= shortest {
			t.Fatalf("read %d never failed in %d runs, though every counting run read at least %d times", n, maxTries, shortest)
		}
	}
}

// Story 16.2 (the room, decision 5): the statistical mode changes no byte of the format. For EACH circuit, with its REAL key (the deterministic setup over the pinned
// Ignition points: the prerequisite is the one the keys package's tests have, and a missing one is a failure, never a skip), the prove step's reply is 4 + 512 + 4 +
// 32*public bytes, the proof un-framed from it re-frames to gnark's 520 B and verifies under gnark against the circuit's own verifying key, and a flipped byte does not.
// (The Rust verifier, `plonk-verifier`, is run over the real binary's output by wallet/tests/plonk.rs and plonk2.rs.)
func TestTheStatisticalModeProofOfEachCircuitIs512BytesAndVerifies(t *testing.T) {
	path, err := srs.FindPins()
	if err != nil {
		t.Fatal(err)
	}
	m, err := srs.ReadPins(path)
	if err != nil {
		t.Fatal(err)
	}
	pins, err := srs.SetupPins(m)
	if err != nil {
		t.Fatalf("prerequisite missing (the pinned Ignition files in AGC_CRS_DIR or ~/.bb-crs): %v", err)
	}
	for _, name := range []string{"one", "two"} {
		circ, _ := keys.ByName(name)
		art, err := keys.BuildFor(circ, srs.CRSDir(), pins)
		if err != nil {
			t.Fatalf("%s: setup: %v", name, err)
		}
		pk, vk, ccs, err := art.Keys()
		if err != nil {
			t.Fatal(err)
		}
		var assignment frontend.Circuit
		if name == "one" {
			v, err := payment.LoadVectors("../../testdata/cases.json")
			if err != nil {
				t.Fatal(err)
			}
			for i := range v.Cases {
				if v.Cases[i].Name == "valid" {
					assignment = v.Cases[i].W.Assignment()
				}
			}
		} else {
			v, err := payment2.LoadVectors("../../testdata/cases2.json")
			if err != nil {
				t.Fatal(err)
			}
			for i := range v.Cases {
				if v.Cases[i].Name == "valid" {
					assignment = v.Cases[i].W.Assignment()
				}
			}
		}
		full, err := frontend.NewWitness(assignment, ecc.BN254.ScalarField())
		if err != nil {
			t.Fatal(err)
		}
		pub, err := full.Public()
		if err != nil {
			t.Fatal(err)
		}
		reply, refusal := proveReply(ccs, pk, full, pub, circuits[name].public)
		if refusal != "" {
			t.Fatalf("%s: refused: %s", name, refusal)
		}
		if want := 4 + proofLen + 4 + 32*circuits[name].public; len(reply) != want {
			t.Fatalf("%s: reply is %d bytes, want %d", name, len(reply), want)
		}
		if binary.LittleEndian.Uint32(reply[:4]) != proofLen {
			t.Fatalf("%s: the proof length field is not %d", name, proofLen)
		}
		p512 := reply[4 : 4+proofLen]
		native := func(p []byte) []byte {
			var b bytes.Buffer
			b.Write(p[:pointsEnd])
			_ = binary.Write(&b, binary.BigEndian, uint32(6))
			b.Write(p[pointsEnd:])
			_ = binary.Write(&b, binary.BigEndian, uint32(0))
			return b.Bytes()
		}
		verify := func(p []byte) error {
			proof := plonk.NewProof(ecc.BN254)
			if _, err := proof.ReadFrom(bytes.NewReader(native(p))); err != nil {
				return err
			}
			return plonk.Verify(proof, vk, pub)
		}
		if err := verify(p512); err != nil {
			t.Fatalf("%s: a statistical-mode proof does not verify under gnark: %v", name, err)
		}
		bad := append([]byte{}, p512...)
		bad[proofLen-1] ^= 1
		if verify(bad) == nil {
			t.Fatalf("%s: a flipped byte verified", name)
		}
	}
}

// zeroCounting serves zero bytes: every candidate is below the modulus, so no draw is re-sampled and the number of reads equals the number of draws.
type zeroCounting struct{ reads atomic.Int64 }

func (z *zeroCounting) Read(p []byte) (int, error) {
	z.reads.Add(1)
	clear(p)
	return len(p), nil
}

// Heiko's S2 (Story 16.2): a test that fails if the statistical option is dropped from proveReply. gnark's default mode draws 9 blinding scalars; the option adds
// the two quotient randomisers (prove.go:336-338), 11 in all. The shipped prove step must read exactly the default's draws plus two.
func TestTheShippedProveStepDrawsTheTwoQuotientRandomisers(t *testing.T) {
	ccs, pk, full, pub := toySetup(t)
	def := &zeroCounting{}
	withReader(t, def)
	if _, err := plonk.Prove(ccs, pk, full); err != nil {
		t.Fatal(err)
	}
	opt := &zeroCounting{}
	withReader(t, opt)
	if _, refusal := proveReply(ccs, pk, full, pub, 1); refusal != "" {
		t.Fatal(refusal)
	}
	if d, o := def.reads.Load(), opt.reads.Load(); d != 9 || o-d != 2 {
		t.Fatalf("draws: default %d (want 9), shipped %d (want default + 2)", d, o)
	}
}
