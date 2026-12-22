#!/usr/bin/env bash
# Story 12.20 (from Vikram's Story 12.8 repro): plant lock entries in a COPY of node/Cargo.lock and run the WHOLE
# gate on it: `cargo audit --file <lock>` from node/ (ignore list node/.cargo/audit.toml) and then
# `testnet/scripts/audit_gate_osv.sh <lock>` (GHSA). Read-only on the tree. Needs cargo-audit and osv-scanner on PATH.
# Usage: audit_gate_plant.sh <case>   cases: real | hickory | atty | gitrustls | blake2pre
# Prints "GATE PASS" (exit 0) or "GATE FAIL" (exit 1) plus the advisory ids seen.
set -uo pipefail
root="$(cd "$(dirname "$0")/../.." && pwd)"
lock="$root/node/Cargo.lock"
tmp="$(mktemp -d)"; trap 'rm -rf "$tmp"' EXIT
case="${1:-real}"
python3 -I - "$lock" "$tmp/Cargo.lock" "$case" <<'PY' || exit 2
import re, sys
src, dst, case = sys.argv[1], sys.argv[2], sys.argv[3]
s = open(src).read()
def pin(s, name, ver, source=None):
    pat = r'(name = "%s"\nversion = )"[^"]+"(\nsource = )("[^"\n]*")(\nchecksum = "[0-9a-f]+")?' % re.escape(name)
    def rep(m):
        return m.group(1) + '"%s"' % ver + m.group(2) + ('"%s"' % source if source else m.group(3))
    new, n = re.subn(pat, rep, s, count=1)
    assert n == 1, name
    return new
if case == "hickory":      # the GHSA-only advisories Story 12.8 fixed
    s = pin(s, "hickory-resolver", "0.26.1")
elif case == "atty":       # atty is not in the lock and its ignore entry is gone (Story 12.20): expected to PASS (warning only)
    s += '\n[[package]]\nname = "atty"\nversion = "0.2.14"\nsource = "registry+https://github.com/rust-lang/crates.io-index"\n'
elif case == "gitrustls":  # vulnerable rustls from a git source (what a [patch.crates-io] produces)
    s = pin(s, "rustls", "0.23.45", "git+https://github.com/rustls/rustls?tag=v/0.23.45#0000000000000000000000000000000000000000")
elif case in ("real", "blake2pre"):  # blake2pre: the real lock already holds blake2 0.11.0-rc.6; RUSTSEC-2019-0019 must NOT be raised
    pass
else:
    raise SystemExit("unknown case")
open(dst, "w").write(s)
PY
cd "$root/node" || exit 2
cargo audit --file "$tmp/Cargo.lock" >"$tmp/out" 2>&1; rc1=$?
"$root/testnet/scripts/audit_gate_osv.sh" "$tmp/Cargo.lock" >"$tmp/osv" 2>&1; rc2=$?
ids="$(cat "$tmp/out" "$tmp/osv" | grep -oE '(RUSTSEC-[0-9]{4}-[0-9]{4}|GHSA-[0-9a-z-]{14})' | sort -u | tr '\n' ' ')"
if [ $rc1 -eq 0 ] && [ $rc2 -eq 0 ]; then verdict=PASS; rc=0; else verdict=FAIL; rc=1; fi
# exit 2 from osv is a tool error, not a verdict: surface it distinctly so CI cannot read it as "failed as expected".
[ $rc2 -ge 2 ] && rc=2
echo "[$case] GATE $verdict (cargo-audit exit $rc1, osv exit $rc2); ids: ${ids:-none}"
[ $rc2 -ge 2 ] && cat "$tmp/osv" >&2
grep -E '^(error|warning):' "$tmp/out" | sort | uniq -c
grep '^OSV FAIL' "$tmp/osv"
exit $rc
