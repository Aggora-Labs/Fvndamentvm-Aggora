#!/bin/bash
# Prices DW-133 / AL-2: gate count and verification-key size of two note-merging circuits against the live one.
# Works in a scratch copy OUTSIDE the repo and never touches circuits/payment. Needs the pinned nargo and bb (toolchain/check.sh).
set -eu
HERE="$(cd "$(dirname "$0")" && pwd)"; REPO="$HERE/../.."
W="$(mktemp -d)"; trap 'rm -rf "$W"' EXIT
for v in base two_in_two_out two_in_one_out; do
  mkdir -p "$W/$v/src"; cp "$REPO/circuits/payment/Nargo.toml" "$W/$v/"
  for f in demurrage hash params tags tree; do cp "$REPO/circuits/payment/src/$f.nr" "$W/$v/src/"; done
done
sed 's/^mod tests;//' "$REPO/circuits/payment/src/main.nr" > "$W/base/src/main.nr"
cp "$HERE/variants/two_in_two_out.nr" "$W/two_in_two_out/src/main.nr"
cp "$HERE/variants/two_in_one_out.nr" "$W/two_in_one_out/src/main.nr"
for v in base two_in_two_out two_in_one_out; do
  ( cd "$W/$v"; nargo compile >/dev/null
    g=$(bb gates -b target/agc_payment.json | grep -o '"circuit_size": *[0-9]*' | grep -o '[0-9]*$')
    bb write_vk -b target/agc_payment.json -t evm -o vk_out >/dev/null 2>&1
    log=$(xxd -s 31 -l 1 -p vk_out/vk); echo "$v gates=$g log_circuit_size=0x$log" )
done
