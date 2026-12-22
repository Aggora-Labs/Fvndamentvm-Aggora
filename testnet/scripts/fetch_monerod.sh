#!/usr/bin/env bash
# Fetch monerod at the pinned version (toolchain/pins.env, H-4), refusing any download whose sha256 differs
# from MONEROD_TARBALL_SHA256 and any monerod binary whose sha256 differs from MONEROD_SHA256 (the binary in that
# tarball). Installs under $AGC_TESTNET_CACHE (default ~/.cache/agc-testnet); touches no shell profile and nothing in
# the repo. Prints the path of the monerod binary on success.
#
#   testnet/scripts/fetch_monerod.sh            # idempotent
#   MONEROD=/path/to/monerod ...                # up.sh uses this instead, if it is the pinned binary (same sha256)
set -euo pipefail
source "$(dirname "${BASH_SOURCE[0]}")/lib.sh"

is_pinned_bin() { [ -x "$1" ] && [ "$(sha256sum "$1" | cut -d' ' -f1)" = "$MONEROD_SHA256" ]; }

if [ -n "${MONEROD:-}" ]; then      # the caller already has one: accept it only if it is byte for byte the pinned binary
  [ -x "$MONEROD" ] || die "MONEROD=$MONEROD is not executable"
  is_pinned_bin "$MONEROD" || die "MONEROD=$MONEROD is not the pinned monerod $MONEROD_VERSION: its sha256 is not MONEROD_SHA256 (toolchain/pins.env)"
  echo "$MONEROD"
  exit 0
fi

[ "$(uname -s)-$(uname -m)" = Linux-x86_64 ] || die "the pinned monerod tarball is Linux x86_64 only, and no other monerod binary is pinned (toolchain/pins.env)"
dest="$CACHE/monero-x86_64-linux-gnu-$MONEROD_VERSION"
mkdir -p "$CACHE"

# A cache hit is the pinned binary itself, re-hashed on every call: the marker file alone would trust a binary changed since.
if is_pinned_bin "$dest/monerod" && [ "$(cat "$dest/.tarball.sha256" 2>/dev/null)" = "$MONEROD_TARBALL_SHA256" ]; then
  echo "$dest/monerod"
  exit 0
fi

tmp="$(mktemp -d)"; trap 'rm -rf "$tmp"' EXIT
say "downloading monerod $MONEROD_VERSION ($MONEROD_URL)" >&2
curl -sSfL --connect-timeout 20 --max-time 900 -o "$tmp/monero.tar.bz2" "$MONEROD_URL"
echo "$MONEROD_TARBALL_SHA256  $tmp/monero.tar.bz2" | sha256sum -c --quiet \
  || die "sha256 mismatch for $MONEROD_URL: refusing to install (pin: $MONEROD_TARBALL_SHA256)"
rm -rf "$dest"
tar -xjf "$tmp/monero.tar.bz2" -C "$CACHE"
[ -x "$dest/monerod" ] || die "the tarball did not contain $dest/monerod"
if ! is_pinned_bin "$dest/monerod"; then
  rm -rf "$dest"
  die "the monerod in the pinned tarball does not have the pinned sha256 (MONEROD_SHA256): refusing it"
fi
echo "$MONEROD_TARBALL_SHA256" > "$dest/.tarball.sha256"
"$dest/monerod" --version | grep -Fq "$MONEROD_VERSION-" || die "monerod at $dest is not $MONEROD_VERSION"
echo "$dest/monerod"
