#!/bin/bash
# Story 1.6: ⚠️ A LABELLED ALTERNATIVE, NOT AGC'S BINDING.  (docs/note-encryption.md, README §5)
#
# AGC's ciphertext binding is Story 2.4's, in circuits/payment/: one in-circuit, domain-tagged Poseidon2 digest per output
# (`hash_ciphertext` under TAG_CIPHERTEXT, over epk || AEAD ciphertext, CT_LEN = 88, then the 32-byte tag field), published
# as `ct_recipient` / `ct_change` and recomputed natively by the node (Stories 2.5, 2.6). `bind/payment.sh` measures THAT.
#
# This script measures the other construction, kept only as an input to Story 2.4's pending operator action on the shape
# of the digests: the superseded test circuit archive/experiments/money-flow/noir/pay, UNCHANGED, plus ONE public input, `ct_binding`, that
# nothing constrains; the node would hash every output's bytes and hand the value to the verifier, so a proof made for one
# value cannot be verified against another. It would itself be a new public input (Story 2.4's `Ask First`), and a
# consensus hash is never "any hash": it must be collision-resistant, domain-tagged and frozen byte for byte. A result on
# archive/experiments/money-flow/noir/pay says nothing about circuits/payment.
#
# usage: bind.sh          (pinned nargo and bb on PATH; the script refuses any other, per toolchain/pins.env)
#
# Every step fails loudly. The expected-FAIL at the end is told apart from any other failure by bb's own words
# ("Proof verification failed"), and is preceded by a control that the same proof, vk and bb PASS with the honest binding.
set -euo pipefail
HERE="$(cd "$(dirname "$0")" && pwd)"
ROOT="$(cd "$HERE/../../.." && pwd)"
PAY="$ROOT/archive/experiments/money-flow/noir/pay"
W="$(mktemp -d)" || exit 1
trap 'rm -rf "$W"' EXIT
die() { echo "bind.sh: $*" >&2; exit 1; }

for tool in nargo bb cargo python3 xxd; do command -v "$tool" > /dev/null || die "$tool is not on PATH"; done
# H-4: the result is labelled "pinned nargo and bb", so refuse any other (the version and the binary, as toolchain/check.sh does).
source "$ROOT/toolchain/pins.env"
[ "$(nargo --version | sed -n 's/^nargo version = //p')" = "$NARGO_VERSION" ] || die "nargo is not the pinned $NARGO_VERSION (toolchain/pins.env)"
[ "$(sha256sum "$(command -v nargo)" | cut -d' ' -f1)" = "$NARGO_BIN_SHA256" ] || die "the nargo on PATH is not the pinned binary (toolchain/pins.env)"
[ "$(bb --version)" = "$BB_VERSION" ] || die "bb is not the pinned $BB_VERSION (toolchain/pins.env)"
[ "$(sha256sum "$(command -v bb)" | cut -d' ' -f1)" = "$BB_BIN_SHA256" ] || die "the bb on PATH is not the pinned binary (toolchain/pins.env)"
[ -f "$PAY/src/main.nr" ] || die "$PAY/src/main.nr not found"

# ---- the two bindings, from the crate that defines them -------------------------------------------------------------
BINDINGS="$(cd "$HERE/.." && cargo run --release --locked --bin binding 2>/dev/null)" || die "cargo run --bin binding failed"
[ -n "$BINDINGS" ] || die "cargo run --bin binding printed nothing"
HONEST="$(printf '%s\n' "$BINDINGS" | sed -n 's/^honest=//p')"
TAMPERED="$(printf '%s\n' "$BINDINGS" | sed -n 's/^tampered=//p')"
HEXRE='^0x[0-9a-f]{64}$'
[[ "$HONEST" =~ $HEXRE ]]   || die "honest binding is not 0x + 64 hex digits: '$HONEST'"
[[ "$TAMPERED" =~ $HEXRE ]] || die "tampered binding is not 0x + 64 hex digits: '$TAMPERED'"
[ "$HONEST" != "$TAMPERED" ] || die "honest and tampered bindings are equal: the bench is not tampering with anything"

# run <name> <dir>: execute, count gates, prove under the Keccak transcript (D-22), verify, print one line
run() {
  local name=$1 dir=$2 O="$2/out"
  ( cd "$dir" && nargo execute > exec.log 2>&1 ) || { tail -5 "$dir/exec.log" >&2; die "$name: nargo execute failed"; }
  local C="$dir/target/pay.json" Wt="$dir/target/pay.gz"
  mkdir -p "$O"
  local gates_all gates
  gates_all="$(bb gates -b "$C" 2>/dev/null | grep -oE '"circuit_size": [0-9]+' | grep -oE '[0-9]+' || true)"
  [ -n "$gates_all" ] || die "$name: bb gates printed no circuit_size"
  [ "$(printf '%s\n' "$gates_all" | wc -l)" = 1 ] || die "$name: bb gates printed several circuit_size values: $(echo $gates_all)"
  gates=$gates_all
  bb write_vk -b "$C" -t evm -o "$O" > /dev/null 2>&1 || die "$name: bb write_vk failed"
  bb prove -b "$C" -w "$Wt" -k "$O/vk" -t evm -o "$O" > "$O/prove.log" 2>&1 || die "$name: bb prove failed"
  local out
  out="$(bb verify -k "$O/vk" -p "$O/proof" -i "$O/public_inputs" -t evm 2>&1)" || die "$name: the honest proof did not verify: $out"
  case "$out" in *"Proof verified successfully"*) ;; *) die "$name: bb verify exited 0 without saying it verified: $out" ;; esac
  local logn; logn=$(( 0x$(xxd -s 31 -l 1 -p "$O/vk") ))
  echo "$name gates=$gates log_circuit_size=$logn proof_B=$(stat -c%s "$O/proof") public_inputs_B=$(stat -c%s "$O/public_inputs") vk_B=$(stat -c%s "$O/vk") verify=PASS"
}

# 1. Baseline: the circuit as it is.
mkdir -p "$W/base" && cp -r "$PAY/Nargo.toml" "$PAY/src" "$PAY/Prover.toml" "$W/base/"
run baseline "$W/base"

# 2. The same circuit with `ct_binding: pub Field` after `city`, and its value in Prover.toml.
mkdir -p "$W/bound" && cp -r "$PAY/Nargo.toml" "$PAY/src" "$PAY/Prover.toml" "$W/bound/"
sed -i 's/city: pub u32,/city: pub u32, ct_binding: pub Field,/' "$W/bound/src/main.nr"
grep -q 'ct_binding: pub Field' "$W/bound/src/main.nr" || die "the patch did not apply: has archive/experiments/money-flow/noir/pay/src/main.nr changed?"
echo "ct_binding = \"$HONEST\"" >> "$W/bound/Prover.toml"
run bound "$W/bound"

# 3. A relay flips one bit of a ciphertext. The node recomputes the binding (`tampered`) and verifies with that.
#    Public inputs are 32-byte big-endian words in argument order: root, epoch, k, age, city, ct_binding (word 5), ...
O="$W/bound/out"
cp "$O/public_inputs" "$W/pi.honest"
python3 - "$W/pi.honest" "$W/pi.tampered" "$HONEST" "$TAMPERED" <<'PY'
import sys
honest_file, tampered_file, honest_hex, tampered_hex = sys.argv[1:5]
b = bytearray(open(honest_file, 'rb').read())
assert len(b) % 32 == 0, f"public inputs are {len(b)} bytes: not whole 32-byte words"
assert len(b) >= 6 * 32, f"public inputs are {len(b)} bytes: no word 5"
h, t = bytes.fromhex(honest_hex[2:]), bytes.fromhex(tampered_hex[2:])
# Overwrite word 5 ONLY if it really is the honest binding: otherwise this would be testing some other word.
assert b[5*32:6*32] == h, f"word 5 is {b[5*32:6*32].hex()}, not the honest binding {honest_hex}: wrong word index?"
assert h != t
b[5*32:6*32] = t
open(tampered_file, 'wb').write(b)
PY
[ "$(stat -c%s "$W/pi.honest")" = "$(stat -c%s "$W/pi.tampered")" ] || die "tampered file has a different size"
# (cmp exits 1 when the files differ, which is expected; the awk is the check: every differing byte, 1-based, lies in 161..192)
{ cmp -l "$W/pi.honest" "$W/pi.tampered" || true; } | awk 'BEGIN { n = 0 } { n++; if ($1 <= 160 || $1 > 192) bad = 1 } END { if (n == 0) bad = 1; exit bad }' \
  || die "tampering did not change exactly the bytes of word 5"

# The control: the SAME proof, vk and bb, with the untouched public inputs, pass immediately before the expected failure.
CONTROL="$(bb verify -k "$O/vk" -p "$O/proof" -i "$W/pi.honest" -t evm 2>&1)" || die "control failed: the honest proof did not verify: $CONTROL"
case "$CONTROL" in *"Proof verified successfully"*) ;; *) die "control: no 'verified successfully' in: $CONTROL" ;; esac
echo "verify with the honest binding:            PASS   (expected PASS: the control)"

set +e
FAILOUT="$(bb verify -k "$O/vk" -p "$O/proof" -i "$W/pi.tampered" -t evm 2>&1)"; RC=$?
set -e
[ "$RC" != 0 ] || die "verification PASSED with one ciphertext bit flipped: the binding does not bind"
case "$FAILOUT" in
  *"Proof verification failed"*) echo "verify with one ciphertext bit flipped:    FAIL   (expected FAIL, and it is bb's verification failure: \"Proof verification failed\")" ;;
  *) die "bb verify failed, but not with a verification failure (a different problem): $FAILOUT" ;;
esac
