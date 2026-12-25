#!/usr/bin/env bash
# Story 26.4: build the signing tool `agc_sign` from ONE reviewed commit, so that two machines can compare one sha256.
#
#   toolchain/build_agc_sign.sh <the reviewed commit, all 40 hex characters> OUTDIR
#
# The build runs in the pinned release image, with Ubuntu's archive as it stood at the pinned moment (the commit's own toolchain/release.env and
# pins.env), so the two machines' system packages cannot differ. It is the release build (toolchain/release_inside.sh) stopped after `agc_sign`.
# OUTDIR must be empty or absent (with Docker Desktop, under the home directory); it receives agc_sign, MANIFEST.txt, packages.txt and SHA256SUMS. Needs git, docker and the network: run it on an
# ORDINARY machine, never on the machine or live system that makes keys. docs/operations/agc-sign-build.md says what is and is not proven.
set -euo pipefail
die() { echo "FAIL: $*" >&2; exit 1; }
commit="${1:-}"; out="${2:-}"
[[ $# -eq 2 && "$commit" =~ ^[0-9a-f]{40}$ && -n "$out" ]] || die "usage: $0 <commit, all 40 hex characters> OUTDIR"
repo="$(cd "$(dirname "${BASH_SOURCE[0]}")/.." && pwd)"
git -C "$repo" cat-file -e "$commit^{commit}" 2>/dev/null || die "$repo does not hold commit $commit"
mkdir -p "$out"; out="$(cd "$out" && pwd)"
[ -z "$(ls -A "$out")" ] || die "$out is not empty"
# The clone the container reads lies beside OUTDIR, not in /tmp: Docker Desktop shares the home directory with a container and not /tmp.
tmp="$(mktemp -d "$(dirname "$out")/.agc-sign-src.XXXXXX")"
trap 'rm -rf "$tmp"' EXIT
git -c core.autocrlf=false -c core.eol=lf clone --quiet --no-local --no-checkout "$repo" "$tmp/src"
git -C "$tmp/src" -c core.autocrlf=false -c core.eol=lf checkout --quiet --detach "$commit"
# A commit from before this option would build the whole release and leave no agc_sign: refused here.
grep -q AGC_SIGN_ONLY "$tmp/src/toolchain/release_inside.sh" || die "commit $commit cannot build agc_sign alone: take a later one"
# shellcheck disable=SC1091
source "$tmp/src/toolchain/release.env"
args=(--rm --platform linux/amd64 -v "$tmp/src:/src:ro" -v "$out:/out" -e "HOST_UID=$(id -u)" -e "HOST_GID=$(id -g)" -e AGC_SIGN_ONLY=1)
# How many compilers run at once: it changes the speed and the memory used, not the bytes.
[ -z "${CARGO_BUILD_JOBS:-}" ] || args+=(-e "CARGO_BUILD_JOBS=$CARGO_BUILD_JOBS")
docker run "${args[@]}" "$RELEASE_IMAGE" bash /src/toolchain/release_inside.sh
echo
echo "commit: $commit"
echo "tool:   $out/agc_sign"
echo "sha256: $(sha256sum "$out/agc_sign" | cut -d' ' -f1)"
