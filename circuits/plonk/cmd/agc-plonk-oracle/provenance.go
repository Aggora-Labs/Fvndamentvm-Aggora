package main

// Story 18.20 criterion 8: the corpora name the prover that made them. `corpus` and `corpus2` write, as the FIRST line of corpus.txt and corpus2.txt,
//
//	# provenance: maker=agc-plonk-oracle maker_sha256=<sha256 of this executable> agc_prover_pin=<AGC_PROVER_SHA256 of toolchain/pins.env>
//	  vk_sha256=<sha256 of the key the corpus is made under> commit=<git rev-parse HEAD, or unknown> zk=statistical
//
// (one line). Every reader skips lines that start with `#`. The proofs of the corpus are made by gnark's prover in its statistical zero-knowledge mode
// (backend.WithStatisticalZeroKnowledge, as agc_prover since Story 16.2), which is what zk=statistical records.

import (
	"crypto/sha256"
	"encoding/hex"
	"fmt"
	"os"
	"os/exec"
	"strings"

	"agc.local/plonk/srs"
)

// provenanceLine is the first line of a corpus made under the key vkBytes (no newline). It dies if toolchain/pins.env or its AGC_PROVER_SHA256 is
// missing: a corpus is made in the repository, against its pins.
func provenanceLine(vkBytes []byte) string {
	self, err := os.Executable()
	if err != nil {
		die("provenance: %v", err)
	}
	exe, err := os.ReadFile(self)
	if err != nil {
		die("provenance: %v", err)
	}
	pinsFile, err := srs.FindPins()
	if err != nil {
		die("provenance: %v", err)
	}
	pins, err := srs.ReadPins(pinsFile)
	if err != nil {
		die("provenance: %v", err)
	}
	prover := pins["AGC_PROVER_SHA256"]
	if prover == "" {
		die("provenance: AGC_PROVER_SHA256 is not in %s", pinsFile)
	}
	commit := "unknown"
	if out, err := exec.Command("git", "rev-parse", "HEAD").Output(); err == nil {
		if c := strings.TrimSpace(string(out)); len(c) == 40 {
			commit = c
		}
	}
	sumOf := func(b []byte) string { s := sha256.Sum256(b); return hex.EncodeToString(s[:]) }
	return fmt.Sprintf("# provenance: maker=agc-plonk-oracle maker_sha256=%s agc_prover_pin=%s vk_sha256=%s commit=%s zk=statistical",
		sumOf(exe), prover, sumOf(vkBytes), commit)
}
