#!/usr/bin/env bash
# Story 28.1: build the release files of the committed source, the same way on every machine. `[CANDIDATE]`: nothing is audited (I-9).
#
#   toolchain/release_build.sh OUTDIR [--crs DIR]
#
# OUTDIR must be empty or absent. It receives agc-<commit>-linux-x86_64.tar.gz, MANIFEST.txt, packages.txt and SHA256SUMS.
# --crs DIR: a directory that already holds bn254_g1.dat and bn254_g2.dat (otherwise 256 MiB are downloaded); both are checked against their pins.
# Needs git, docker and the network. Nothing else of this machine reaches the build: it runs in the pinned image (toolchain/release.env) on a
# fresh clone of HEAD, so uncommitted work is refused here rather than silently left out. docs/operations/verify-a-build.md.
set -euo pipefail
die() { echo "release_build: $*" >&2; exit 1; }
usage="usage: toolchain/release_build.sh OUTDIR [--crs DIR]"
out=""; crs=""
while [ $# -gt 0 ]; do
  case "$1" in
    --crs) [ $# -ge 2 ] || die "$usage"; crs="$(cd "$2" && pwd)"; shift 2 ;;
    -*) die "$usage" ;;
    *) [ -z "$out" ] || die "$usage"; out="$1"; shift ;;
  esac
done
[ -n "$out" ] || die "$usage"
repo="$(cd "$(dirname "${BASH_SOURCE[0]}")/.." && pwd)"
# shellcheck disable=SC1091
source "$repo/toolchain/release.env"
[ -z "$(git -C "$repo" status --porcelain)" ] || die "the working tree is not clean: commit or remove the changes first (git status)"
commit="$(git -C "$repo" rev-parse HEAD)"
mkdir -p "$out"; out="$(cd "$out" && pwd)"
[ -z "$(ls -A "$out")" ] || die "$out is not empty"
tmp="$(mktemp -d)"
trap 'rm -rf "$tmp"' EXIT
git -c core.autocrlf=false -c core.eol=lf clone --quiet --no-local "$repo" "$tmp/src"
git -C "$tmp/src" -c core.autocrlf=false -c core.eol=lf checkout --quiet --detach "$commit"
args=(--rm --platform linux/amd64 -v "$tmp/src:/src:ro" -v "$out:/out" -e "HOST_UID=$(id -u)" -e "HOST_GID=$(id -g)")
[ -z "$crs" ] || args+=(-v "$crs:/crs:ro")
# How many compilers run at once: it changes the speed and the memory used, not the bytes.
[ -z "${CARGO_BUILD_JOBS:-}" ] || args+=(-e "CARGO_BUILD_JOBS=$CARGO_BUILD_JOBS")
docker run "${args[@]}" "$RELEASE_IMAGE" bash /src/toolchain/release_inside.sh
