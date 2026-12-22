#!/usr/bin/env bash
# Story 16.23: the test of toolchain/check_assurance_inputs.sh (the `assurance` job's input check). It must FAIL, with a `MISSING` line and exit 1,
# when an input is missing; this proves it for the cases that need no Go, no Ignition files and no big disk, so it runs in the `audit-trees` job too:
#
#   bash toolchain/check_assurance_inputs_test.sh
#
#   1. an AGC_CRS_DIR with no Ignition files          -> exit 1, a MISSING line naming the Ignition setup file and the fetch command
#   2. free space just under the threshold            -> a fake `df` reporting 14.2 GiB fails the 15 GB check (the free-space figure is FLOORED, never rounded up)
#   3. free space exactly at the threshold            -> passes the space check
#   4. a scratch root that cannot hold the threshold  -> the override AGC_ASSURANCE_MIN_FREE_GB=999999 fails with a MISSING scratch-space line
#   5. a key missing from toolchain/pins.env          -> a MISSING line for that pin, never an "unbound variable" abort
#   6. an Ignition file with the wrong bytes          -> a MISSING line naming the pin; 7. no pinned Go under HOME -> a MISSING line; 8. a corpus file absent (a
#      copy of the script in a tree without plonk-verifier/) -> a MISSING line; 9. cargo/protoc/rsync off PATH -> MISSING lines (each exit 1)
# Read-only on the tree: case 5 works on a copy of the script in a temp directory.
set -uo pipefail
root="$(cd "$(dirname "$0")/.." && pwd)"
script="$root/toolchain/check_assurance_inputs.sh"
tmp="$(mktemp -d)"; trap 'rm -rf "$tmp"' EXIT
fails=0
ok()  { echo "  ok   $1"; }
bad() { echo "  FAIL $1" >&2; fails=$((fails+1)); }

echo "== 1. a bad AGC_CRS_DIR"
out="$(AGC_CRS_DIR="$tmp/no-such-crs-dir" bash "$script" "$tmp" 2>&1 </dev/null)"; rc=$?
[ $rc -eq 1 ] && ok "exit 1" || bad "exit $rc, wanted 1"
echo "$out" | grep -q "^MISSING the Ignition setup file $tmp/no-such-crs-dir/bn254_g1.dat: " && ok "MISSING line names bn254_g1.dat" || bad "no MISSING line for bn254_g1.dat: $out"
echo "$out" | grep -q "crs.aztec.network/g1.dat" && ok "and the command that makes it" || bad "no fetch command in the output"
echo "$out" | grep -q "no suite was started" && ok "and says no suite was started" || bad "does not say that no suite was started"

echo "== 2 and 3. free space is floored, in bytes"
mkdir -p "$tmp/bin"
fakedf() { printf '#!/bin/bash\necho Avail\necho %s\n' "$1" > "$tmp/bin/df"; chmod +x "$tmp/bin/df"; }
fakedf 15246891827      # 14.2 GiB: df -B1G would print 15 and pass
out="$(PATH="$tmp/bin:$PATH" bash "$script" "$tmp" 2>&1 </dev/null)"; rc=$?
echo "$out" | grep -q "^MISSING 15 GB of scratch space" && ok "14.2 GiB fails the 15 GB check" || bad "14.2 GiB did not fail the space check: $(echo "$out" | grep -i scratch)"
[ $rc -eq 1 ] && ok "exit 1" || bad "exit $rc, wanted 1"
fakedf 16106127360      # exactly 15 GiB
out="$(PATH="$tmp/bin:$PATH" bash "$script" "$tmp" 2>&1 </dev/null)"
echo "$out" | grep -q "ok   scratch space: 15.0 GB free" && ok "exactly 15 GiB passes the space check" || bad "15 GiB did not pass: $(echo "$out" | grep -i scratch)"
rm -f "$tmp/bin/df"

echo "== 4. a scratch root that cannot hold the threshold (the override)"
out="$(AGC_ASSURANCE_MIN_FREE_GB=999999 bash "$script" "$tmp" 2>&1 </dev/null)"; rc=$?
[ $rc -eq 1 ] && echo "$out" | grep -q "^MISSING 999999 GB of scratch space" && ok "exit 1 and a MISSING scratch-space line" || bad "exit $rc: $(echo "$out" | grep -i scratch)"

echo "== 5. a key missing from pins.env"
mkdir -p "$tmp/fake/toolchain"
cp "$script" "$tmp/fake/toolchain/"
grep -v '^GO_VERSION=' "$root/toolchain/pins.env" > "$tmp/fake/toolchain/pins.env"
out="$(bash "$tmp/fake/toolchain/check_assurance_inputs.sh" "$tmp" 2>&1 </dev/null)"; rc=$?
echo "$out" | grep -q "unbound variable" && bad "an unbound-variable abort: $out" || ok "no unbound-variable abort"
echo "$out" | grep -q "^MISSING the pin GO_VERSION in toolchain/pins.env" && ok "a MISSING line for GO_VERSION" || bad "no MISSING line for GO_VERSION: $(echo "$out" | head -3)"
[ $rc -eq 1 ] && ok "exit 1" || bad "exit $rc, wanted 1"

echo "== 6. an Ignition file that is there but is not the pinned bytes"
mkdir -p "$tmp/crs"; echo "not the ignition setup" > "$tmp/crs/bn254_g1.dat"; echo "not the g2 file" > "$tmp/crs/bn254_g2.dat"
out="$(AGC_CRS_DIR="$tmp/crs" bash "$script" "$tmp" 2>&1 </dev/null)"; rc=$?
echo "$out" | grep -q "^MISSING the pinned Ignition setup file $tmp/crs/bn254_g1.dat (its sha256 is not BN254_CRS_SHA256" && ok "wrong bytes in g1.dat: a MISSING line naming the pin" || bad "no sha MISSING line for g1: $(echo "$out" | grep -i ignition)"
echo "$out" | grep -q "^MISSING the pinned Ignition setup file $tmp/crs/bn254_g2.dat (its sha256 is not BN254_G2_SHA256" && ok "wrong bytes in g2.dat: a MISSING line naming the pin" || bad "no sha MISSING line for g2"
[ $rc -eq 1 ] && ok "exit 1" || bad "exit $rc, wanted 1"

echo "== 7. no pinned Go under HOME"
out="$(HOME="$tmp/emptyhome" bash "$script" "$tmp" 2>&1 </dev/null)"; rc=$?
echo "$out" | grep -q "^MISSING the pinned Go .* at $tmp/emptyhome/toolchains/go/bin/go: " && ok "a MISSING line for the pinned Go, with the command that installs it" || bad "no Go MISSING line: $(echo "$out" | head -3)"
[ $rc -eq 1 ] && ok "exit 1" || bad "exit $rc, wanted 1"

echo "== 8. a corpus file that is not there (a copy of the script in a tree without plonk-verifier/)"
mkdir -p "$tmp/fake2/toolchain"; cp "$script" "$tmp/fake2/toolchain/"; cp "$root/toolchain/pins.env" "$tmp/fake2/toolchain/"
out="$(bash "$tmp/fake2/toolchain/check_assurance_inputs.sh" "$tmp" 2>&1 </dev/null)"; rc=$?
echo "$out" | grep -q "^MISSING plonk-verifier/corpus/payments.txt: " && ok "a MISSING line for a corpus file" || bad "no corpus MISSING line: $(echo "$out" | head -3)"
[ $rc -eq 1 ] && ok "exit 1" || bad "exit $rc, wanted 1"

echo "== 9. cargo, protoc and rsync off PATH (every other tool the script needs stays on it, so the MISSING lines are the ONLY reason)"
mkdir -p "$tmp/emptybin"
for t in bash dirname sha256sum cut df awk sed tr tail head grep cat mkdir rm date; do
  p="$(command -v "$t" 2>/dev/null)" && [ -n "$p" ] && ln -sf "$p" "$tmp/emptybin/$t"
done
for t in cargo protoc rsync; do [ ! -e "$tmp/emptybin/$t" ] || bad "test setup: $t is visible on the stripped PATH"; done
out="$(PATH="$tmp/emptybin" /bin/bash "$script" "$tmp" 2>&1 </dev/null)"; rc=$?
for t in cargo protoc rsync; do
  echo "$out" | grep -q "^MISSING $t on PATH: " && ok "a MISSING line for $t" || bad "no MISSING line for $t: $(echo "$out" | head -6)"
done
echo "$out" | grep -q "^MISSING the pin " && bad "a pin line appeared: the script did not find pins.env in this environment" || ok "pins.env was found (the tool lines are not an artefact of a broken environment)"
[ $rc -eq 1 ] && ok "exit 1" || bad "exit $rc, wanted 1"

echo
if [ $fails -eq 0 ]; then echo "check_assurance_inputs test: ALL PASSED"; exit 0; fi
echo "check_assurance_inputs test: $fails FAILED" >&2; exit 1
