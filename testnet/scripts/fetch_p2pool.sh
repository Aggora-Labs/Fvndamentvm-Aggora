#!/usr/bin/env bash
# Fetch the P2Pool SOURCE at the pinned revision (toolchain/pins.env, Story 19.12 / F10), refusing any download whose sha256 differs from
# P2POOL_TARBALL_SHA256 and any tree whose source digest differs from P2POOL_TREE_SHA256. Installs under $AGC_TESTNET_CACHE (default ~/.cache/agc-testnet);
# touches no shell profile and nothing in the repo. Prints the path of the extracted source tree on success.
#
# Only the SOURCE is pinned (a P2Pool binary is not reproducible bit for bit). The GitHub archive holds no submodules; the merge-mining driver
# (testnet/tools/p2pool_mm_driver) needs two (robin-hood-hashing's single header and the CPU probe of P2Pool's RandomX fork), which this script fetches by their own pins.
#
#   testnet/scripts/fetch_p2pool.sh             # idempotent
#   P2POOL=/path/to/p2pool-src ...              # use this tree instead, if it is the pinned one: src/merkle.cpp present and the source digest
#                                               # P2POOL_TREE_SHA256 (no marker file needed: a git checkout of the commit with the two submodules works)
#   P2POOL_TARBALL=/path/x.tar.gz ...           # offline: use these archives instead of downloading them, each only if its sha256 is its pin
#   P2POOL_ROBINHOOD_TARBALL=/path/rh.tar.gz P2POOL_RANDOMX_TARBALL=/path/rx.tar.gz
set -euo pipefail
source "$(dirname "${BASH_SOURCE[0]}")/lib.sh"
source "$(dirname "${BASH_SOURCE[0]}")/../../toolchain/pins.env"

# The digest is the check. The marker (.agc-p2pool-pin) only records how a cached tree was made; it is never required.
mark_ok() { [ -f "$1/src/merkle.cpp" ] && [ "$(tree_sha "$1" 2>/dev/null)" = "$P2POOL_TREE_SHA256" ]; }
# An archive from a local file (offline) or the network; refused unless its sha256 is the pin.
get_archive() {   # <local override or empty> <url> <pinned sha256> <out> <what>
  if [ -n "$1" ]; then cp "$1" "$4"; else curl -sSfL --connect-timeout 20 --max-time 900 -o "$4" "$2"; fi
  echo "$3  $4" | sha256sum -c --quiet || die "sha256 mismatch for the $5 archive: refusing to install (pin: $3)"
}
# A digest of every source file under src/ and external/src/crypto and the three submodule files the driver compiles: a cache hit re-hashes them against P2POOL_TREE_SHA256, as fetch_monerod.sh re-hashes its binary.
tree_sha() { (cd "$1" && find src external/src/crypto external/src/RandomX/src/cpu.cpp external/src/RandomX/src/cpu.hpp external/src/robin-hood-hashing/src/include/robin_hood.h -type f -print0 | LC_ALL=C sort -z | xargs -0 sha256sum | sha256sum | cut -d' ' -f1); }

if [ -n "${P2POOL:-}" ]; then      # the caller already has a tree: accept it only if its source digest is the pinned one
  [ -d "$P2POOL" ] || die "P2POOL=$P2POOL is not a directory"
  mark_ok "$P2POOL" || die "P2POOL=$P2POOL is not the pinned P2Pool $P2POOL_VERSION ($P2POOL_COMMIT): its source digest is not P2POOL_TREE_SHA256 (toolchain/pins.env)"
  echo "$P2POOL"
  exit 0
fi

dest="$CACHE/p2pool-$P2POOL_VERSION-src"
mkdir -p "$CACHE"
if [ -d "$dest" ] && mark_ok "$dest"; then echo "$dest"; exit 0; fi

tmp="$(mktemp -d)"; trap 'rm -rf "$tmp"' EXIT
[ -n "${P2POOL_TARBALL:-}" ] || say "downloading P2Pool $P2POOL_VERSION ($P2POOL_URL)" >&2
get_archive "${P2POOL_TARBALL:-}" "$P2POOL_URL" "$P2POOL_TARBALL_SHA256" "$tmp/p2pool.tar.gz" "P2Pool"
tar -xzf "$tmp/p2pool.tar.gz" -C "$tmp"
src="$tmp/p2pool-$P2POOL_COMMIT"            # GitHub names the top directory after the commit: that name IS the revision check
[ -f "$src/src/merkle.cpp" ] || die "the P2Pool tarball is not the tree of commit $P2POOL_COMMIT (no $src/src/merkle.cpp)"
# the two submodules the driver needs, by their own pinned archives: robin_hood.h and RandomX's cpu.hpp/cpu.cpp
get_archive "${P2POOL_ROBINHOOD_TARBALL:-}" "$P2POOL_ROBINHOOD_URL" "$P2POOL_ROBINHOOD_TARBALL_SHA256" "$tmp/rh.tar.gz" "robin-hood-hashing"
get_archive "${P2POOL_RANDOMX_TARBALL:-}" "$P2POOL_RANDOMX_URL" "$P2POOL_RANDOMX_TARBALL_SHA256" "$tmp/rx.tar.gz" "RandomX (P2Pool fork)"
mkdir -p "$src/external/src/RandomX" "$src/external/src/robin-hood-hashing"
tar -xzf "$tmp/rx.tar.gz" -C "$src/external/src/RandomX" --strip-components=1
tar -xzf "$tmp/rh.tar.gz" -C "$src/external/src/robin-hood-hashing" --strip-components=1
rm -rf "$dest"
mv "$src" "$dest"
echo "$P2POOL_COMMIT $P2POOL_TARBALL_SHA256" > "$dest/.agc-p2pool-pin"
mark_ok "$dest" || { rm -rf "$dest"; die "the extracted tree does not have the pinned source digest (P2POOL_TREE_SHA256): refusing it"; }
echo "$dest"
