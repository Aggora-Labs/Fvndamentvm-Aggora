package srs

import (
	"bytes"
	"crypto/sha256"
	"encoding/binary"
	"io"
	"os"
	"path/filepath"
	"testing"

	"github.com/consensys/gnark-crypto/ecc/bn254"
	"github.com/consensys/gnark-crypto/ecc/bn254/fp"
)

// Story 16.11 (DW-806): the G1 and G2 files the pins were taken from are traced to the Ignition ceremony from sources the pins did not come from.
// Two independent artifacts, neither of which the pins cover. NEITHER shows the ceremony was honest (that is Aztec's assumption, docs/design.md
// section 3.3); they show the pinned files ARE the ceremony's points, in a second encoding and in the sealed transcript as published.

const pay2Powers = 131075 // payment2.Powers; srs does not import the circuit

// (a) bn254_g1_compressed.dat, a second encoding of the first 2^17 points that is already in the CRS directory (made by the Aztec tooling the
// wallet's earlier prover downloaded; it holds 131,072 points of 32 bytes). CONVENTION, read off the data (all 131,072 points) and written here:
// 32 bytes, x big-endian in the low 254 bits; bit 255 (0x80 of the first byte) is set exactly when y is ODD; bit 254 (0x40) is the point-at-
// infinity flag and is never set here. gnark-crypto's own compressed form uses the top two bits differently (0b10 / 0b11 mean "smallest /
// largest y"), so G1Affine.SetBytes cannot decode this file: the test recovers y = sqrt(x^3 + 3) and takes the root of the flagged parity.
// Point 0 is the generator (x = 1), which the file stores like any other point.
func TestG1MatchesTheCompressedFile(t *testing.T) {
	path := filepath.Join(CRSDir(), "bn254_g1_compressed.dat")
	cf, err := os.Open(path)
	if err != nil {
		if os.Getenv("AGC_IGNITION_CROSSCHECK") == "1" {
			t.Fatalf("AGC_IGNITION_CROSSCHECK=1 and %s is absent (%v)", path, err)
		}
		t.Skipf("%s is absent: the compressed cross-check is not run here (set AGC_IGNITION_CROSSCHECK=1 to make that a failure)", path)
	}
	defer cf.Close()
	st, err := cf.Stat()
	if err != nil {
		t.Fatal(err)
	}
	needSetup(t)
	uf, err := os.Open(filepath.Join(CRSDir(), "bn254_g1.dat"))
	if err != nil {
		t.Fatal(err)
	}
	defer uf.Close()
	n := int(st.Size() / 32)
	if n < payPowers {
		t.Fatalf("%s holds %d points, fewer than the payment circuit's %d", path, n, payPowers)
	}
	cbuf, ubuf := make([]byte, 32*n), make([]byte, 64*n)
	if _, err := io.ReadFull(cf, cbuf); err != nil {
		t.Fatal(err)
	}
	if _, err := io.ReadFull(uf, ubuf); err != nil {
		t.Fatal(err)
	}
	if int64(len(cbuf)) != st.Size() {
		t.Fatalf("%s is %d bytes, not a whole number of 32-byte points", path, st.Size())
	}
	h := sha256.Sum256(cbuf)
	t.Logf("compressed file: %d points, %d bytes, sha256 %x (recorded in circuits/plonk/results/reproduce-*.txt; a second artifact, not a pin)", n, st.Size(), h)
	for i := 0; i < n; i++ {
		c := cbuf[32*i : 32*i+32]
		if c[0]&0x40 != 0 {
			t.Fatalf("point %d carries the infinity flag", i)
		}
		odd := c[0]&0x80 != 0
		xb := clone(c)
		xb[0] &= 0x3f
		var x, y, rhs fp.Element
		if err := x.SetBytesCanonical(xb); err != nil {
			t.Fatalf("point %d: x is not canonical: %v", i, err)
		}
		rhs.Square(&x).Mul(&rhs, &x)
		var three fp.Element
		three.SetUint64(3)
		rhs.Add(&rhs, &three)
		if y.Sqrt(&rhs) == nil {
			t.Fatalf("point %d: x^3 + 3 is not a square: not a curve point", i)
		}
		if yIsOdd(&y) != odd {
			y.Neg(&y)
		}
		var p bn254.G1Affine
		p.X, p.Y = x, y
		want := ubuf[64*i : 64*i+64]
		var got [64]byte
		xx, yy := p.X.Bytes(), p.Y.Bytes()
		copy(got[:32], xx[:])
		copy(got[32:], yy[:])
		if !bytes.Equal(got[:], want) {
			t.Fatalf("point %d: the compressed file decodes to a different point than bn254_g1.dat holds", i)
		}
	}
}

func yIsOdd(y *fp.Element) bool { b := y.Bytes(); return b[31]&1 == 1 }

// (b) The ceremony's own sealed transcript. AGC_IGNITION_TRANSCRIPTS names a directory holding transcript00.dat as published by the Ignition
// ceremony (fetched and checked by toolchain/trace_ignition.sh). FORMAT, read off the file and written here: a 28-byte manifest of seven
// big-endian uint32 (transcript number, total transcripts, total G1 points, total G2 points, G1 points in this file, G2 points in this file,
// start_from); then the G1 points, 64 bytes each; then the G2 points, 128 bytes each; then a 64-byte BLAKE2b-512 checksum of everything before it
// (checked by the script, with b2sum). Each 32-byte field element is four uint64 limbs, each limb big-endian, LEAST significant limb first (the
// bytes of a big-endian element with its eight-byte groups in reverse order); G1 is x then y; G2 is x.c0, x.c1, y.c0, y.c1. The first G1 point of
// transcript00 is [tau^1]G1, NOT the generator, and the first G2 point is [tau]G2. So: bn254_g1.dat point i (i >= 1) is transcript point i-1,
// point 0 is the generator (which Load checks), and bn254_g2.dat is G2 point 0 of the transcript.
func TestFilesAreTheCeremonysTranscript(t *testing.T) {
	dir := os.Getenv("AGC_IGNITION_TRANSCRIPTS")
	if dir == "" {
		if os.Getenv("AGC_IGNITION_CROSSCHECK") == "1" {
			t.Fatal("AGC_IGNITION_CROSSCHECK=1 and AGC_IGNITION_TRANSCRIPTS is not set (run toolchain/trace_ignition.sh)")
		}
		t.Skip("AGC_IGNITION_TRANSCRIPTS is not set: the transcript trace is not run here (toolchain/trace_ignition.sh runs it)")
	}
	needSetup(t)
	tf, err := os.Open(filepath.Join(dir, "transcript00.dat"))
	if err != nil {
		t.Fatalf("AGC_IGNITION_TRANSCRIPTS is set and %v", err)
	}
	defer tf.Close()
	var man [7]uint32
	mb := make([]byte, 28)
	if _, err := io.ReadFull(tf, mb); err != nil {
		t.Fatal(err)
	}
	for i := range man {
		man[i] = binary.BigEndian.Uint32(mb[4*i:])
	}
	if man[0] != 0 || man[1] != 20 || man[2] != 100_800_000 || man[3] != 1 || man[4] != 5_040_000 || man[5] != 2 || man[6] != 0 {
		t.Fatalf("transcript00.dat's manifest is %v, not (0, 20, 100800000, 1, 5040000, 2, 0)", man)
	}
	st, err := tf.Stat()
	if err != nil {
		t.Fatal(err)
	}
	g2Off := int64(28) + int64(man[4])*64
	if want := g2Off + int64(man[5])*128 + 64; st.Size() != want {
		t.Fatalf("transcript00.dat is %d bytes, its manifest says %d", st.Size(), want)
	}

	// G1: the first pay2Powers points of the pinned file against the transcript's first pay2Powers-1 points.
	uf, err := os.Open(filepath.Join(CRSDir(), "bn254_g1.dat"))
	if err != nil {
		t.Fatal(err)
	}
	defer uf.Close()
	ubuf := make([]byte, 64*pay2Powers)
	if _, err := io.ReadFull(uf, ubuf); err != nil {
		t.Fatal(err)
	}
	tbuf := make([]byte, 64*(pay2Powers-1))
	if _, err := tf.ReadAt(tbuf, 28); err != nil {
		t.Fatal(err)
	}
	_, _, g1gen, _ := bn254.Generators()
	gx, gy := g1gen.X.Bytes(), g1gen.Y.Bytes()
	if !bytes.Equal(ubuf[:32], gx[:]) || !bytes.Equal(ubuf[32:64], gy[:]) {
		t.Fatal("point 0 of bn254_g1.dat is not the generator")
	}
	for i := 1; i < pay2Powers; i++ {
		if got, want := fromLimbs(tbuf[64*(i-1):64*i]), ubuf[64*i:64*(i+1)]; !bytes.Equal(got, want) {
			t.Fatalf("bn254_g1.dat point %d is not transcript00.dat's point %d", i, i-1)
		}
	}

	// G2: [tau]G2 is the transcript's first G2 point.
	g2t := make([]byte, 128)
	if _, err := tf.ReadAt(g2t, g2Off); err != nil {
		t.Fatal(err)
	}
	g2f, err := os.ReadFile(filepath.Join(CRSDir(), "bn254_g2.dat"))
	if err != nil {
		t.Fatal(err)
	}
	if !bytes.Equal(fromLimbs(g2t), g2f) {
		t.Fatal("bn254_g2.dat is not transcript00.dat's first G2 point, [tau]G2")
	}
	t.Logf("bn254_g1.dat points 0..%d and bn254_g2.dat are the sealed Ignition transcript00.dat's (point 0 is the generator)", pay2Powers-1)
}

// fromLimbs turns 32-byte-field sequences from the transcript's limb order into big-endian bytes: every 32 bytes are four eight-byte groups,
// least significant first; the result has them most significant first.
func fromLimbs(b []byte) []byte {
	out := make([]byte, len(b))
	for f := 0; f < len(b); f += 32 {
		for l := 0; l < 4; l++ {
			copy(out[f+8*(3-l):f+8*(4-l)], b[f+8*l:f+8*(l+1)])
		}
	}
	return out
}
