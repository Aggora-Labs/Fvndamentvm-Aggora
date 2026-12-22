#!/bin/bash
# Story 16.11 (DW-805): rebuild agc_prover and both circuits' keys on THIS machine by every route that could differ, and compare each digest with its
# pin in toolchain/pins.env. One output line per run: ROUTE|label|digest|pin|MATCH or DIFF. It edits no pin and writes only to a temp directory.
#   circuits/plonk/results/reproduce.sh            needs the pinned Go at ~/toolchains/go, the Ignition files in $AGC_CRS_DIR or ~/.bb-crs, and a
#                                                  committed HEAD (route R2 builds `git archive HEAD`: run it on a clean tree to test the tree)
#   R1 the tree twice; R2 a `git archive HEAD` copy at another path; R3 a clean HOME (empty Go build cache); R4 the keys, default build, twice per
#   circuit; R5 the keys with `-tags purego` (no assembly field code), twice per circuit. Never run beside another build.sh (they share a lock).
# The record of the run of 2026-11-14 is circuits/plonk/results/reproduce-20261114.txt. `[CANDIDATE]`: nothing clears I-9.
REPO="$(cd "$(dirname "$0")/../../.." && pwd)"
SP="$(mktemp -d)"; export TMPDIR="$SP"; trap 'rm -rf "$SP"' EXIT
source "$REPO/toolchain/pins.env"
NDIFF=0
# MATCH needs a non-empty digest equal to a non-empty pin (a failed build gives an empty digest and must never match an unset pin).
cmp_() { if [ -n "$3" ] && [ -n "$4" ] && [ "$3" = "$4" ]; then echo "$1|$2|$3|$4|MATCH"; else NDIFF=$((NDIFF+1)); echo "$1|$2|$3|$4|DIFF"; fi; }
H0=$HOME
cd "$REPO"
echo "TREE|$(git rev-parse HEAD)|$(if [ -z "$(git status --porcelain -- circuits/plonk toolchain)" ]; then echo clean; else echo "DIRTY: R2 builds HEAD, not the working tree"; fi)"
for i in 1 2; do
  d=$(mktemp -d); s=$("$REPO/circuits/plonk/cmd/agc_prover/build.sh" "$d" | tail -1); cmp_ R1 "tree build $i" "$s" "$AGC_PROVER_SHA256";
done
c=$(mktemp -d); git archive HEAD circuits/plonk toolchain | tar -x -C "$c"
d=$(mktemp -d); s=$("$c/circuits/plonk/cmd/agc_prover/build.sh" "$d" | tail -1); cmp_ R2 "git archive HEAD copy at $(basename $c)" "$s" "$AGC_PROVER_SHA256"
h=$(mktemp -d); mkdir -p "$h/toolchains"; ln -s "$H0/toolchains/go" "$h/toolchains/go"
d=$(mktemp -d); s=$(HOME="$h" "$REPO/circuits/plonk/cmd/agc_prover/build.sh" "$d" | tail -1); cmp_ R3 "clean HOME, empty cache" "$s" "$AGC_PROVER_SHA256"
export PATH=$H0/toolchains/go/bin:$PATH GOTOOLCHAIN=local GOFLAGS=-mod=vendor GOPROXY=off
cd "$REPO/circuits/plonk"
keys() { # route label tags circuit
  o=$(mktemp -d); if [ -n "$3" ]; then go run -tags "$3" ./cmd/agc-plonk setup -circuit "$4" -out "$o" > "$o/log" 2>&1; else go run ./cmd/agc-plonk setup -circuit "$4" -out "$o" > "$o/log" 2>&1; fi
  if [ "$4" = one ]; then p=agc_payment; pk=$PLONK_PK_SHA256; vk=$PLONK_VK_SHA256; else p=agc_payment2; pk=$PLONK2_PK_SHA256; vk=$PLONK2_VK_SHA256; fi
  cmp_ "$1" "$2 pk" "$(sha256sum "$o/$p.pk" | cut -d' ' -f1)" "$pk"
  cmp_ "$1" "$2 vk" "$(sha256sum "$o/$p.vk" | cut -d' ' -f1)" "$vk"
  [ -s "$o/$p.pk" ] || { echo "setup $1 $2 produced no key; its log:" >&2; tail -5 "$o/log" >&2; }
}
for i in 1 2; do keys R4 "one-input default run $i" "" one; done
for i in 1 2; do keys R4 "two-input default run $i" "" two; done
for i in 1 2; do keys R5 "one-input purego run $i" purego one; done
for i in 1 2; do keys R5 "two-input purego run $i" purego two; done
echo "DONE $NDIFF DIFF"
[ "$NDIFF" = 0 ]
