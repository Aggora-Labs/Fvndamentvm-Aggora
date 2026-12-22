#!/bin/bash
# Reproducible build of agc_prover (Story 14.6): vendored dependencies (-mod=vendor, no network), -trimpath, CGO_ENABLED=0, no VCS stamp, no build id.
#   circuits/plonk/cmd/agc_prover/build.sh OUTDIR          writes OUTDIR/agc_prover and prints its sha256
# Run twice into two clean directories the two files are byte-identical on a machine with the pinned Go (toolchain/pins.env GO_VERSION);
# the sha256 is the pin AGC_PROVER_SHA256 (toolchain/check.sh checks it). The binary is NEVER committed.
set -euo pipefail
[ $# -eq 1 ] || { echo "usage: $0 OUTDIR" >&2; exit 2; }
out="$1"; mkdir -p "$out"; out="$(cd "$out" && pwd)"
src="$(cd "$(dirname "$0")/../.." && pwd)"          # circuits/plonk
# DW-704: `go build -trimpath` does NOT trim the absolute path of gnark-crypto's assembly-only packages (field/asm/element_*w): their file names
# land in .gopclntab as <checkout>/circuits/plonk/vendor/..., so the hash depended on WHERE the tree was checked out (the runner's
# /home/runner/work/... gave b42067c6, a checkout here gave d6924241; the earlier pin only reproduced because a Go build cache kept objects from
# mutants.py's /tmp directory). Passing -asmflags=-trimpath records the flag, and with it the path, in the binary. So the build runs from ONE fixed
# path, a symlink, under a lock (the symlink is shared). The binary then holds /tmp/agc-prover-src/... whatever the checkout.
canon=/tmp/agc-prover-src
exec 9>"$canon.lock"; flock 9
ln -sfn "$src" "$canon"
cd "$canon"
# DW-843: the shared Go build cache is keyed by content, not by directory, so an object built from any OTHER path (mutants.py's temp
# trees, a second checkout) is reused here and carries its path into the binary: on 2026-11-14 the main machine built d56cb353 through its
# shared cache and the pinned 96d6b906 through an empty one. So this build keeps a cache of its own, which only this fixed path ever fills.
export GOCACHE="$HOME/.cache/agc-prover-gocache"
export PATH="$HOME/toolchains/go/bin:$PATH" GOTOOLCHAIN=local GOFLAGS=-mod=vendor GOPROXY=off CGO_ENABLED=0 GOOS=linux GOARCH=amd64
go build -trimpath -buildvcs=false -ldflags="-buildid= -s -w" -o "$out/agc_prover" ./cmd/agc_prover
sha256sum "$out/agc_prover" | cut -d' ' -f1
