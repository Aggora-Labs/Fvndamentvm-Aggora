#!/usr/bin/env bash
# Story 19.16 (D-834): fetch the P2Pool PROGRAM at the pinned release (toolchain/pins.env, P2POOL_BIN_*): the maintainer's release binary of
# P2Pool v4.18.1, refusing any tarball whose sha256 is not P2POOL_BIN_TARBALL_SHA256 and any p2pool binary whose sha256 is not P2POOL_BIN_SHA256.
# Installs under $AGC_TESTNET_CACHE (default ~/.cache/agc-testnet) and writes nothing anywhere else (its scratch directory is inside the cache too);
# touches no shell profile and nothing in the repo. Prints the path of the p2pool binary on success.
#
# The binary is the maintainer's: its relation to the pinned SOURCE (P2POOL_COMMIT, fetch_p2pool.sh) is trust in the maintainer, not a rebuild.
#
#   testnet/scripts/fetch_p2pool_bin.sh                     # idempotent; a cache hit is re-hashed on every call
#   P2POOL_BIN=/path/to/p2pool ...                          # use this binary instead, only if it is byte for byte the pinned one
#   P2POOL_BIN_TARBALL=/path/p2pool-v4.18.1-linux-x64.tar.gz ...   # offline: this file instead of a download, still refused unless its sha256 is the pin
#   PINS_FILE=/path/pins.env ...                            # another pin file (the offline self-test, test_story_19_16.py); default toolchain/pins.env
set -euo pipefail
source "$(dirname "${BASH_SOURCE[0]}")/lib.sh"
if [ -n "${PINS_FILE:-}" ]; then
  # shellcheck disable=SC1090
  source "$PINS_FILE"
fi
for v in P2POOL_VERSION P2POOL_BIN_TARBALL_NAME P2POOL_BIN_TARBALL_SHA256 P2POOL_BIN_URL P2POOL_BIN_SHA256; do
  [ -n "${!v:-}" ] || die "$v is not set in the pin file (${PINS_FILE:-toolchain/pins.env})"
done

is_pinned_bin() { [ -f "$1" ] && [ -x "$1" ] && [ "$(sha256sum "$1" | cut -d' ' -f1)" = "$P2POOL_BIN_SHA256" ]; }

if [ -n "${P2POOL_BIN:-}" ]; then
  is_pinned_bin "$P2POOL_BIN" || die "P2POOL_BIN=$P2POOL_BIN is not the pinned P2Pool $P2POOL_VERSION binary: its sha256 is not P2POOL_BIN_SHA256 ($P2POOL_BIN_SHA256, ${PINS_FILE:-toolchain/pins.env})"
  echo "$P2POOL_BIN"
  exit 0
fi

[ "$(uname -s)-$(uname -m)" = Linux-x86_64 ] || die "the pinned P2Pool tarball is Linux x86_64 only, and no other P2Pool binary is pinned (toolchain/pins.env)"
dest="$CACHE/p2pool-bin-$P2POOL_VERSION"
mkdir -p "$CACHE"

# A cache hit is the pinned binary itself, re-hashed on every call: the marker alone would trust a binary changed since.
if is_pinned_bin "$dest/p2pool" && [ "$(cat "$dest/.tarball.sha256" 2>/dev/null)" = "$P2POOL_BIN_TARBALL_SHA256" ]; then
  echo "$dest/p2pool"
  exit 0
fi

tmp="$(mktemp -d "$CACHE/.fetch-p2pool-bin.XXXXXX")"; trap 'rm -rf "$tmp"' EXIT
if [ -n "${P2POOL_BIN_TARBALL:-}" ]; then
  [ -f "$P2POOL_BIN_TARBALL" ] || die "P2POOL_BIN_TARBALL=$P2POOL_BIN_TARBALL is not a file"
  cp "$P2POOL_BIN_TARBALL" "$tmp/p2pool.tar.gz"
else
  say "downloading P2Pool $P2POOL_VERSION binary ($P2POOL_BIN_URL)" >&2
  curl -sSfL --connect-timeout 20 --max-time 900 -o "$tmp/p2pool.tar.gz" "$P2POOL_BIN_URL" \
    || die "could not download $P2POOL_BIN_URL. Offline: fetch $P2POOL_BIN_TARBALL_NAME elsewhere, check it (sha256 $P2POOL_BIN_TARBALL_SHA256), copy it here and run again with P2POOL_BIN_TARBALL=/path/$P2POOL_BIN_TARBALL_NAME"
fi
echo "$P2POOL_BIN_TARBALL_SHA256  $tmp/p2pool.tar.gz" | sha256sum -c --quiet >/dev/null 2>&1 \
  || die "sha256 mismatch for the P2Pool $P2POOL_VERSION release tarball ($P2POOL_BIN_TARBALL_NAME): refusing to install (pin P2POOL_BIN_TARBALL_SHA256: $P2POOL_BIN_TARBALL_SHA256). A moved release is never re-pinned silently."
# No member may leave the extraction directory (an absolute path or a .. component).
members=$(tar -tzf "$tmp/p2pool.tar.gz") || die "the P2Pool tarball cannot be listed: refusing it"
if grep -Eq '(^/|(^|/)\.\.(/|$))' <<<"$members"; then die "the P2Pool tarball has a member outside its own directory: refusing it"; fi
if tar -tvzf "$tmp/p2pool.tar.gz" | grep -Eq '^[lh]'; then die "the p2pool tarball has a link member: refusing it"; fi
mkdir "$tmp/x"
tar -xzf "$tmp/p2pool.tar.gz" -C "$tmp/x" --no-same-owner
mapfile -t found < <(find "$tmp/x" -type f -name p2pool)
[ "${#found[@]}" = 1 ] || die "the pinned P2Pool tarball does not hold exactly one file named p2pool (found ${#found[@]})"
is_pinned_bin "${found[0]}" || die "the p2pool in the pinned tarball does not have the pinned sha256 (P2POOL_BIN_SHA256: $P2POOL_BIN_SHA256): refusing it"
"${found[0]}" --version 2>/dev/null | grep -Fq "P2Pool $P2POOL_VERSION" || die "the p2pool in the pinned tarball does not say it is P2Pool $P2POOL_VERSION"
rm -rf "$dest"
mkdir -p "$dest"
cp -p "${found[0]}" "$dest/p2pool"
echo "$P2POOL_BIN_TARBALL_SHA256" > "$dest/.tarball.sha256"
is_pinned_bin "$dest/p2pool" || { rm -rf "$dest"; die "the installed p2pool does not have the pinned sha256: refusing it"; }
echo "$dest/p2pool"
