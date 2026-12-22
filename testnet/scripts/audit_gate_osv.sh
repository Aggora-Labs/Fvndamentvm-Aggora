#!/usr/bin/env bash
# Story 12.20: the OSV half of the advisory gate. osv-scanner reads GHSA, which `cargo audit` (RustSec only) cannot.
# Usage: audit_gate_osv.sh <Cargo.lock>   (osv-scanner on PATH; ignore list node/osv-scanner.toml)
# Fails (exit 1) on any finding that has NO RUSTSEC id: those are the GitHub-only advisories. Findings that carry a
# RUSTSEC id are cargo-audit's to judge (its policy: vulnerabilities deny; unmaintained/unsound/yanked warn).
set -uo pipefail
root="$(cd "$(dirname "$0")/../.." && pwd)"
lock="${1:-$root/node/Cargo.lock}"
tmp="$(mktemp -d)"; trap 'rm -rf "$tmp"' EXIT
osv-scanner scan source --config "$root/node/osv-scanner.toml" --lockfile "$lock" --format json >"$tmp/out.json" 2>"$tmp/err"
rc=$?
# osv-scanner exits 0 (clean) or 1 (findings); anything else, or unparseable output, is an error, never a pass.
if [ $rc -ne 0 ] && [ $rc -ne 1 ]; then echo "osv-scanner failed (exit $rc)" >&2; cat "$tmp/err" >&2; exit 2; fi
python3 -I - "$tmp/out.json" <<'PY'
import json, sys
d = json.load(open(sys.argv[1]))
bad = []
for r in d.get("results", []):
    for p in r.get("packages", []):
        for g in p.get("groups", []):
            ids = g.get("ids", [])
            if not any(i.startswith("RUSTSEC-") for i in ids):
                bad.append((p["package"]["name"], p["package"]["version"], ids))
for n, v, ids in bad:
    print("OSV FAIL: %s %s: %s" % (n, v, ", ".join(ids)))
sys.exit(3 if bad else 0)
PY
py=$?
# 3 = findings (reported as 1); anything else non-zero is a parse error, never a pass.
case $py in 0) exit 0 ;; 3) exit 1 ;; *) echo "could not parse osv-scanner output" >&2; exit 2 ;; esac

