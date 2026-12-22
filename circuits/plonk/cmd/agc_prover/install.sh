#!/bin/bash
# Make the wallet's PLONK assets in DIR (default $AGC_PLONK_DIR or ~/.agc-plonk): agc_prover (built reproducibly), agc_payment.pk / agc_payment.vk (the
# deterministic Story 14.4 setup, ~10 s) and agc_payment2.pk / agc_payment2.vk (the Story 14.7 two-input circuit's, ~20 s; needs the pinned Ignition files in $AGC_CRS_DIR or ~/.bb-crs). Each is compared with its pin in toolchain/pins.env and
# the script FAILS on a mismatch. Nothing it writes is ever committed. Idempotent: an asset that already matches its pin is left alone.
set -euo pipefail
here="$(cd "$(dirname "$0")" && pwd)"; root="$here/../../../.."
dir="${1:-${AGC_PLONK_DIR:-$HOME/.agc-plonk}}"; mkdir -p "$dir"; dir="$(cd "$dir" && pwd)"
pin() { sed -n "s/^$1=//p" "$root/toolchain/pins.env" | head -1; }
sum() { [ -f "$1" ] && sha256sum "$1" | cut -d' ' -f1 || echo none; }
if [ "$(sum "$dir/agc_prover")" != "$(pin AGC_PROVER_SHA256)" ]; then
  tmp="$(mktemp -d)"; got="$("$here/build.sh" "$tmp" | tail -1)"
  [ "$got" = "$(pin AGC_PROVER_SHA256)" ] || { echo "agc_prover built to $got, the pin is $(pin AGC_PROVER_SHA256)" >&2; rm -rf "$tmp"; exit 1; }
  install -m 0755 "$tmp/agc_prover" "$dir/agc_prover"; rm -rf "$tmp"
fi
if [ "$(sum "$dir/agc_payment.pk")" != "$(pin PLONK_PK_SHA256)" ] || [ "$(sum "$dir/agc_payment.vk")" != "$(pin PLONK_VK_SHA256)" ]; then
  tmp="$(mktemp -d)"
  (cd "$here/../.." && PATH="$HOME/toolchains/go/bin:$PATH" GOTOOLCHAIN=local GOFLAGS=-mod=vendor GOPROXY=off go run ./cmd/agc-plonk setup -out "$tmp" >/dev/null)
  [ "$(sum "$tmp/agc_payment.pk")" = "$(pin PLONK_PK_SHA256)" ] && [ "$(sum "$tmp/agc_payment.vk")" = "$(pin PLONK_VK_SHA256)" ] \
    || { echo "the setup's keys do not match the pins in toolchain/pins.env" >&2; rm -rf "$tmp"; exit 1; }
  install -m 0644 "$tmp/agc_payment.pk" "$tmp/agc_payment.vk" "$dir/"; rm -rf "$tmp"
fi
if [ "$(sum "$dir/agc_payment2.pk")" != "$(pin PLONK2_PK_SHA256)" ] || [ "$(sum "$dir/agc_payment2.vk")" != "$(pin PLONK2_VK_SHA256)" ]; then
  tmp="$(mktemp -d)"
  (cd "$here/../.." && PATH="$HOME/toolchains/go/bin:$PATH" GOTOOLCHAIN=local GOFLAGS=-mod=vendor GOPROXY=off go run ./cmd/agc-plonk setup -circuit two -out "$tmp" >/dev/null)
  [ "$(sum "$tmp/agc_payment2.pk")" = "$(pin PLONK2_PK_SHA256)" ] && [ "$(sum "$tmp/agc_payment2.vk")" = "$(pin PLONK2_VK_SHA256)" ] \
    || { echo "the two-input setup's keys do not match PLONK2_PK_SHA256 / PLONK2_VK_SHA256 in toolchain/pins.env" >&2; rm -rf "$tmp"; exit 1; }
  install -m 0644 "$tmp/agc_payment2.pk" "$tmp/agc_payment2.vk" "$dir/"; rm -rf "$tmp"
fi
echo "$dir"
