#!/bin/bash
# Story 16.11 (DW-806): trace the pinned Ignition files to the ceremony's own sealed transcript, a source the pins were not taken from.
#   toolchain/trace_ignition.sh [DIR]     DIR (default: a new temp directory) receives transcript00.dat if it is not already there
# It fetches transcript00.dat (322,560,348 bytes) from the bucket that holds Aztec's Ignition transcripts, prints its URL, size and sha256, checks the
# transcript's own trailing BLAKE2b-512 checksum, then runs the Go test that compares the first 131,075 points of bn254_g1.dat and all of bn254_g2.dat
# with it (circuits/plonk/srs TestFilesAreTheCeremonysTranscript; the format is written in that test's comment). Needs network for the fetch only.
# This shows our files ARE the ceremony's points; it does not show the ceremony was honest (Aztec's assumption, docs/design.md section 3.3).
set -euo pipefail
URL='https://aztec-ignition.s3.eu-west-2.amazonaws.com/MAIN%20IGNITION/sealed/transcript00.dat'
SIZE=322560348
here="$(cd "$(dirname "$0")" && pwd)"
dir="${1:-$(mktemp -d)}"; mkdir -p "$dir"
f="$dir/transcript00.dat"
echo "url    $URL"
if [ -f "$f" ] && [ "$(stat -c %s "$f")" -gt "$SIZE" ]; then rm -f "$f"; fi   # an oversized partial cannot be resumed
if [ ! -f "$f" ] || [ "$(stat -c %s "$f")" != "$SIZE" ]; then
  curl -sS --fail -C - -o "$f" "$URL"
fi
[ "$(stat -c %s "$f")" = "$SIZE" ] || { echo "transcript00.dat is not $SIZE bytes" >&2; exit 1; }
echo "size   $SIZE"
echo "sha256 $(sha256sum "$f" | cut -d' ' -f1)"
want="$(tail -c 64 "$f" | od -An -tx1 | tr -d ' \n')"
got="$(head -c -64 "$f" | b2sum | cut -d' ' -f1)"
[ "$got" = "$want" ] && echo "blake2b-512 of the transcript equals its own trailing checksum" || { echo "the transcript's trailing checksum does not match (got $got, file says $want)" >&2; exit 1; }
cd "$here/../circuits/plonk"
export PATH="$HOME/toolchains/go/bin:$PATH" GOTOOLCHAIN=local GOFLAGS=-mod=vendor GOPROXY=off
# The transcript trace is the evidence and must run (CROSSCHECK=1 turns a skip into a failure). The compressed-file cross-check is a second encoding that only some
# machines hold: it runs, and must pass, where bn254_g1_compressed.dat is present, and is skipped where it is absent.
AGC_IGNITION_CROSSCHECK=1 AGC_IGNITION_TRANSCRIPTS="$dir" go test ./srs/ -count=1 -v -run 'TestFilesAreTheCeremonysTranscript'
if [ -f "${AGC_CRS_DIR:-$HOME/.bb-crs}/bn254_g1_compressed.dat" ]; then
  AGC_IGNITION_CROSSCHECK=1 go test ./srs/ -count=1 -v -run 'TestG1MatchesTheCompressedFile'
else
  echo "bn254_g1_compressed.dat is absent: the compressed-file cross-check is skipped (the transcript trace above is the evidence)"
fi
