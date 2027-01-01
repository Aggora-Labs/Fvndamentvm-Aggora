#!/usr/bin/env bash
# Story 28.1: try the archive on a CLEAN Ubuntu system: the pinned image with nothing installed, no Rust, no Go, no network. Each program is started,
# and each does one small real thing: the node prints its constants, the miner hashes, the wallet is created, the prover proves a payment.
#
#   toolchain/release_smoke.sh OUTDIR        (OUTDIR: what toolchain/release_build.sh wrote; needs docker, python3 and this source tree)
#
# `--inside` is the part that runs in the container; do not use it by hand.
set -euo pipefail
die() { echo "release_smoke: $*" >&2; exit 1; }

if [ "${1:-}" != --inside ]; then
  [ $# -eq 1 ] || die "usage: toolchain/release_smoke.sh OUTDIR"
  out="$(cd "$1" && pwd)"
  repo="$(cd "$(dirname "${BASH_SOURCE[0]}")/.." && pwd)"
  # shellcheck disable=SC1091
  source "$repo/toolchain/release.env"
  # shellcheck disable=SC1091
  source "$repo/toolchain/pins.env"
  tmp="$(mktemp -d)"
  trap 'rm -rf "$tmp"' EXIT
  # The prover's input: the repository's own valid test payments (their keys are test values).
  python3 -I - "$repo/circuits/plonk/testdata" "$tmp" <<'PY'
import json, sys
src, out = sys.argv[1], sys.argv[2]
for name, f in (("one", "cases.json"), ("two", "cases2.json")):
    case = next(c for c in json.load(open(f"{src}/{f}"))["cases"] if c["name"] == "valid")
    json.dump(case["w"], open(f"{out}/{name}.json", "w"))
PY
  cp "${BASH_SOURCE[0]}" "$tmp/smoke.sh"
  chmod -R a+rX "$tmp"
  docker run --rm --platform linux/amd64 --network none -v "$out:/out:ro" -v "$tmp:/in:ro" \
    -e "PK1=$PLONK_PK_SHA256" -e "VK1=$PLONK_VK_SHA256" -e "PK2=$PLONK2_PK_SHA256" -e "VK2=$PLONK2_VK_SHA256" \
    "$RELEASE_IMAGE" bash /in/smoke.sh --inside
  exit 0
fi

say() { echo "== $*"; }
for t in cargo rustc go gcc; do ! command -v "$t" >/dev/null || die "this is not a clean system: $t is installed"; done
(cd /out && sha256sum -c SHA256SUMS)
mkdir /tmp/agc && tar -xzf /out/agc-*.tar.gz -C /tmp/agc --no-same-owner
cd /tmp/agc/agc-*
sha256sum -c SHA256SUMS
for f in bin/agc_node bin/agc_miner bin/agc-wallet plonk/agc_prover; do
  say "libraries of $f"
  libs="$(ldd "$f" 2>&1 || true)"; echo "$libs"
  ! grep -q 'not found' <<< "$libs" || die "$f needs a library that a clean Ubuntu does not have"
done

say "agc_node"
bin/agc_node --version
bin/agc_node --help >/dev/null
constants="$(bin/agc_node --print-constants --network testnet)"
grep -q AGC_COINBASE_MATURITY <<< "$constants" || die "agc_node printed no constants: $constants"

say "agc_miner"
bin/agc_miner --help >/dev/null
bin/agc_miner --hashrate-seconds 5

say "agc-wallet"
# With no command it prints its usage and ends with an error.
usage="$(bin/agc-wallet 2>&1 || true)"
grep -q 'usage: agc-wallet' <<< "$usage" || die "agc-wallet printed no usage: $usage"
# A throwaway wallet. What `create` prints (the seed) is not written to the log.
printf 'throwaway wallet\nthrowaway wallet\nI understand that losing my seed means losing my coins permanently\n' \
  | bin/agc-wallet --wallet /tmp/wallet/w.agcw --passphrase-stdin --network test create >/dev/null
printf 'throwaway wallet\n' | bin/agc-wallet --wallet /tmp/wallet/w.agcw --passphrase-stdin --network test address

say "agc_prover"
rc=0; bin_out="$(plonk/agc_prover 2>&1)" || rc=$?
[ "$rc" = 2 ] && [ "$bin_out" = "agc_prover: error: usage" ] || die "agc_prover with no arguments: status $rc, $bin_out"
prove() { # circuit, key stem, pk pin, vk pin, expected reply bytes
  plonk/agc_prover -circuit "$1" -pk "plonk/$2.pk" -vk "plonk/$2.vk" -pk-sha256 "$3" -vk-sha256 "$4" < "/in/$1.json" > "/tmp/$1.proof"
  [ "$(stat -c %s "/tmp/$1.proof")" = "$5" ] || die "the $1-input proof reply is $(stat -c %s "/tmp/$1.proof") bytes, not $5"
  echo "a $1-input payment proved"
}
# The reply: two 4-byte counts, a 512-byte proof, 32 bytes for each of the 10 or 13 public inputs.
prove one agc_payment "$PK1" "$VK1" 840
prove two agc_payment2 "$PK2" "$VK2" 936
say "agc-report.sh"
bin/agc_miner --version
bin/agc-wallet --version
./agc-report.sh --network testnet --out /tmp/report.txt >/dev/null
for wanted in 'agc_node: [0-9]' 'agc_miner: [0-9]' 'agc-wallet: [0-9]' 'genesis id of this program: [0-9a-f]\{64\}' 'source commit (MANIFEST.txt): [0-9a-f]\{40\}'; do
  grep -q "$wanted" /tmp/report.txt || die "the report does not hold: $wanted"
done
say "every program ran"
