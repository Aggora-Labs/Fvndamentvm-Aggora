#!/usr/bin/env bash
# Story 12.8: the advisory gate's self-test. A copy of node/Cargo.lock with rustls pinned back to the
# vulnerable 0.23.45 (RUSTSEC-2026-0346..0349) MUST make `cargo audit` fail. Exit 0 only if it does.
set -uo pipefail
root="$(cd "$(dirname "$0")/../.." && pwd)"
tmp="$(mktemp -d)"
trap 'rm -rf "$tmp"' EXIT
lock="$root/node/Cargo.lock"
python3 -I - "$lock" "$tmp/Cargo.lock" <<'PY' || exit 2
import re, sys
src = open(sys.argv[1]).read()
new, n = re.subn(r'(name = "rustls"\nversion = )"[^"]+"(\nsource = "registry[^\n]*"\n)(checksum = "[0-9a-f]+"\n)?',
                 r'\1"0.23.45"\2', src, count=1)
assert n == 1, "rustls entry not found"
open(sys.argv[2], "w").write(new)
PY
cd "$root/node" || exit 2
if cargo audit --file "$tmp/Cargo.lock" >"$tmp/out" 2>&1; then
  echo "SELF-TEST FAILED: cargo audit passed a lock with rustls 0.23.45" >&2
  exit 1
fi
grep -qE "RUSTSEC-2026-034[6-9]" "$tmp/out" || { echo "SELF-TEST FAILED: audit failed, but not on the rustls advisories" >&2; cat "$tmp/out" >&2; exit 1; }
echo "audit gate self-test OK: the planted rustls 0.23.45 pin is refused"
