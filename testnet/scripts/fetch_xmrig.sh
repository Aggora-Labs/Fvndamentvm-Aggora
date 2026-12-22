#!/usr/bin/env bash
# Story 19.16 (D-834): fetch xmrig at the pinned release (toolchain/pins.env, XMRIG_*): the static Linux build of xmrig v6.27.0, refusing any tarball
# whose sha256 is not XMRIG_TARBALL_SHA256 and any xmrig binary whose sha256 is not XMRIG_SHA256. Installs under $AGC_TESTNET_CACHE
# (default ~/.cache/agc-testnet) and writes nothing anywhere else (its scratch directory is inside the cache too); touches no shell profile and
# nothing in the repo. Prints the path of the xmrig binary on success.
#
# ⚠️ The release's donation (1 % of the time, first after 49.5 to 148.5 minutes; src/donate.h and src/net/strategies/DonateStrategy.cpp at the tag)
# is a build constant: p2pool_real.sh never lets one xmrig process live 45 minutes, so the donation timer never fires (testnet/results/story-19-16/pins.md).
#
#   testnet/scripts/fetch_xmrig.sh                          # idempotent; a cache hit is re-hashed on every call
#   XMRIG=/path/to/xmrig ...                                # use this binary instead, only if it is byte for byte the pinned one
#   XMRIG_TARBALL=/path/xmrig-6.27.0-linux-static-x64.tar.gz ...   # offline: this file instead of a download, still refused unless its sha256 is the pin
#   PINS_FILE=/path/pins.env ...                            # another pin file (the offline self-test, test_story_19_16.py); default toolchain/pins.env
set -euo pipefail
source "$(dirname "${BASH_SOURCE[0]}")/lib.sh"
if [ -n "${PINS_FILE:-}" ]; then
  # shellcheck disable=SC1090
  source "$PINS_FILE"
fi
for v in XMRIG_VERSION XMRIG_TARBALL_NAME XMRIG_TARBALL_SHA256 XMRIG_URL XMRIG_SHA256; do
  [ -n "${!v:-}" ] || die "$v is not set in the pin file (${PINS_FILE:-toolchain/pins.env})"
done

is_pinned_bin() { [ -f "$1" ] && [ -x "$1" ] && [ "$(sha256sum "$1" | cut -d' ' -f1)" = "$XMRIG_SHA256" ]; }

if [ -n "${XMRIG:-}" ]; then
  is_pinned_bin "$XMRIG" || die "XMRIG=$XMRIG is not the pinned xmrig $XMRIG_VERSION binary: its sha256 is not XMRIG_SHA256 ($XMRIG_SHA256, ${PINS_FILE:-toolchain/pins.env})"
  echo "$XMRIG"
  exit 0
fi

[ "$(uname -s)-$(uname -m)" = Linux-x86_64 ] || die "the pinned xmrig tarball is Linux x86_64 only, and no other xmrig binary is pinned (toolchain/pins.env)"
dest="$CACHE/xmrig-$XMRIG_VERSION"
mkdir -p "$CACHE"

if is_pinned_bin "$dest/xmrig" && [ "$(cat "$dest/.tarball.sha256" 2>/dev/null)" = "$XMRIG_TARBALL_SHA256" ]; then
  echo "$dest/xmrig"
  exit 0
fi

tmp="$(mktemp -d "$CACHE/.fetch-xmrig.XXXXXX")"; trap 'rm -rf "$tmp"' EXIT
if [ -n "${XMRIG_TARBALL:-}" ]; then
  [ -f "$XMRIG_TARBALL" ] || die "XMRIG_TARBALL=$XMRIG_TARBALL is not a file"
  cp "$XMRIG_TARBALL" "$tmp/xmrig.tar.gz"
else
  say "downloading xmrig $XMRIG_VERSION ($XMRIG_URL)" >&2
  curl -sSfL --connect-timeout 20 --max-time 900 -o "$tmp/xmrig.tar.gz" "$XMRIG_URL" \
    || die "could not download $XMRIG_URL. Offline: fetch $XMRIG_TARBALL_NAME elsewhere, check it (sha256 $XMRIG_TARBALL_SHA256), copy it here and run again with XMRIG_TARBALL=/path/$XMRIG_TARBALL_NAME"
fi
echo "$XMRIG_TARBALL_SHA256  $tmp/xmrig.tar.gz" | sha256sum -c --quiet >/dev/null 2>&1 \
  || die "sha256 mismatch for the xmrig $XMRIG_VERSION release tarball ($XMRIG_TARBALL_NAME): refusing to install (pin XMRIG_TARBALL_SHA256: $XMRIG_TARBALL_SHA256). A moved release is never re-pinned silently."
members=$(tar -tzf "$tmp/xmrig.tar.gz") || die "the xmrig tarball cannot be listed: refusing it"
if grep -Eq '(^/|(^|/)\.\.(/|$))' <<<"$members"; then die "the xmrig tarball has a member outside its own directory: refusing it"; fi
if tar -tvzf "$tmp/xmrig.tar.gz" | grep -Eq '^[lh]'; then die "the xmrig tarball has a link member: refusing it"; fi
mkdir "$tmp/x"
tar -xzf "$tmp/xmrig.tar.gz" -C "$tmp/x" --no-same-owner
mapfile -t found < <(find "$tmp/x" -type f -name xmrig)
[ "${#found[@]}" = 1 ] || die "the pinned xmrig tarball does not hold exactly one file named xmrig (found ${#found[@]})"
is_pinned_bin "${found[0]}" || die "the xmrig in the pinned tarball does not have the pinned sha256 (XMRIG_SHA256: $XMRIG_SHA256): refusing it"
"${found[0]}" --version 2>/dev/null | grep -Fq "XMRig ${XMRIG_VERSION#v}" || die "the xmrig in the pinned tarball does not say it is XMRig ${XMRIG_VERSION#v}"
rm -rf "$dest"
mkdir -p "$dest"
# the binary alone: the release's config.json names the maintainer's donation pool, and xmrig reads a config.json beside its binary by default
cp -p "${found[0]}" "$dest/xmrig"
echo "$XMRIG_TARBALL_SHA256" > "$dest/.tarball.sha256"
is_pinned_bin "$dest/xmrig" || { rm -rf "$dest"; die "the installed xmrig does not have the pinned sha256: refusing it"; }
echo "$dest/xmrig"
