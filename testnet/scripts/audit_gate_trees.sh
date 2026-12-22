#!/usr/bin/env bash
# Story 16.23 (N-9, category 19): the advisory gate over EVERY dependency tree that ships, not only node/Cargo.lock.
#
#   audit_gate_trees.sh [--no-fetch]            judge every tree listed in toolchain/audit_trees.txt (the ONE list: D-38)
#   audit_gate_trees.sh [--no-fetch] --one cargo|go <file>
#                                               judge ONE file (used by audit_gate_trees_test.sh to judge a planted COPY)
#
# Exit 0: every tree passes. Exit 1: a tree FAILS the gate (a finding the policy denies; the advisory ids are printed).
# Exit 2: a tool error, an unparseable result or an unreachable advisory database: NEVER a pass ("advisory database unavailable").
#
# Rust trees (kind `cargo`): exactly what the `audit` job does for node/Cargo.lock, for each lock:
#   (1) `cargo audit --file <lock>` run from node/, so that ONE ignore list, node/.cargo/audit.toml, applies to every tree. WARNING: the list is SHARED:
#       an entry in it needs a reason that holds for the tree it was added for (every entry names that tree), and an entry silently also ignores
#       that advisory in every other tree. Vulnerabilities fail; unmaintained, unsound and yanked are warnings (the policy of node/.cargo/README.md).
#   (2) `bash testnet/scripts/audit_gate_osv.sh <lock>` (osv-scanner, GHSA): fails on a finding with NO RUSTSEC id; ignore list node/osv-scanner.toml.
# Go modules (kind `go`): osv-scanner reads the module's `require` list and the gate fails on ANY finding not in node/osv-scanner.toml. The node's
#   "no RUSTSEC id" rule does not apply: Go advisories carry GO-/GHSA- ids and nothing else judges them (gate_go below; it is not a flag on the Rust rule).
#
# --no-fetch: do not refresh the RustSec database; allowed ONLY when ~/.cargo/advisory-db is already present, and it SAYS SO on every run. Without it
#   an unreachable database is exit 2. osv-scanner always needs the network (its own failure is exit 2 too).
set -uo pipefail
root="$(cd "$(dirname "$0")/../.." && pwd)"
list="${AUDIT_TREES_LIST:-$root/toolchain/audit_trees.txt}"   # the override exists for audit_gate_trees_test.sh (a two-tree list with stubbed tools); CI uses the real list
nofetch=""; one_kind=""; one_file=""
while [ $# -gt 0 ]; do
  case "$1" in
    --no-fetch) nofetch=1 ;;
    --one) [ -n "${2:-}" ] && [ -n "${3:-}" ] || { echo "usage: audit_gate_trees.sh [--no-fetch] --one cargo|go <file>" >&2; exit 2; }
           one_kind="$2"; one_file="$3"; shift 2 ;;
    *) echo "usage: audit_gate_trees.sh [--no-fetch] [--one cargo|go <file>]" >&2; exit 2 ;;
  esac
  shift
done
tmp="$(mktemp -d)"; trap 'rm -rf "$tmp"' EXIT

if [ -n "$nofetch" ]; then
  db="${CARGO_HOME:-$HOME/.cargo}/advisory-db"
  if [ ! -d "$db/crates" ]; then echo "advisory database unavailable: --no-fetch needs $db, which is not there" >&2; exit 2; fi
  echo "NOTE: --no-fetch: the RustSec database was NOT refreshed; judged against $db as of its last fetch ($(git -C "$db" log -1 --format=%cs 2>/dev/null || echo unknown))."
fi

ids_of() { grep -ohE '(RUSTSEC-[0-9]{4}-[0-9]{4}|GHSA-[0-9a-z-]{14}|GO-[0-9]{4}-[0-9]{4,5})' "$@" 2>/dev/null | sort -u | tr '\n' ' '; }

# gate_cargo <lock>: prints one verdict line; returns 0 pass, 1 fail, 2 tool error.
gate_cargo() {
  local lock="$1" rc1 rc2 out="$tmp/ca.out" osv="$tmp/ca.osv"
  ( cd "$root/node" && cargo audit ${nofetch:+--no-fetch} --file "$lock" ) </dev/null >"$out" 2>&1; rc1=$?
  if [ $rc1 -ne 0 ] && grep -qE "couldn't fetch advisory database|error loading advisory database" "$out"; then
    echo "[$lock] TOOL ERROR: advisory database unavailable (cargo audit exit $rc1)"; sed -n 1,6p "$out" >&2; return 2
  fi
  if [ $rc1 -ne 0 ] && ! grep -qE "vulnerabilit(y|ies) found" "$out"; then
    echo "[$lock] TOOL ERROR: cargo audit exit $rc1 with no verdict"; sed -n 1,10p "$out" >&2; return 2
  fi
  bash "$root/testnet/scripts/audit_gate_osv.sh" "$lock" </dev/null >"$osv" 2>&1; rc2=$?
  if [ $rc2 -ge 2 ]; then echo "[$lock] TOOL ERROR: osv-scanner (exit $rc2): advisory database unavailable or output unparseable"; sed -n 1,6p "$osv" >&2; return 2; fi
  local verdict=PASS rc=0 ids
  if [ $rc1 -ne 0 ] || [ $rc2 -ne 0 ]; then verdict=FAIL; rc=1; fi
  ids="$(ids_of "$out" "$osv")"
  # on PASS the ids are warnings only (unmaintained, unsound, yanked) or entries on the ignore lists: seen, not denied
  echo "[$lock] GATE $verdict (cargo-audit exit $rc1, osv exit $rc2); ids$([ $rc -eq 0 ] && echo ' (seen, not denied)'): ${ids:-none}"
  grep -E '^OSV FAIL' "$osv"
  return $rc
}

# gate_go <go.mod>: osv-scanner on the module's requires; ANY finding fails (the Rust rule's RUSTSEC carve-out does not exist for Go).
gate_go() {
  local mod="$1" rc
  osv-scanner scan source --config "$root/node/osv-scanner.toml" --lockfile "$mod" --format json </dev/null >"$tmp/go.json" 2>"$tmp/go.err"; rc=$?
  # osv-scanner 2.x exits 0 or 1 here (2.6.0 returned 0 beside a finding on the Go module): the JSON is the verdict, never the exit code alone.
  if [ $rc -ne 0 ] && [ $rc -ne 1 ]; then echo "[$mod] TOOL ERROR: osv-scanner exit $rc (advisory database unavailable, or nothing it could read)"; sed -n 1,6p "$tmp/go.err" >&2; return 2; fi
  # A clean module prints `"results": []` too, so "nothing found" cannot be told from "nothing scanned" by the JSON: the scan log says how many packages were read.
  local scanned; scanned="$(sed -n 's/.*found \([0-9][0-9]*\) package.*/\1/p' "$tmp/go.err" | head -1)"
  if [ -z "$scanned" ] || [ "$scanned" -eq 0 ]; then echo "[$mod] TOOL ERROR: no packages scanned (osv-scanner read ${scanned:-no} packages): never a pass"; sed -n 1,4p "$tmp/go.err" >&2; return 2; fi
  python3 -I - "$tmp/go.json" "$mod" <<'PY'
import json, sys
try:
    d = json.load(open(sys.argv[1]))
    results = d.get("results")
except Exception as e:
    print("[%s] TOOL ERROR: could not parse osv-scanner output (%s)" % (sys.argv[2], e)); sys.exit(2)
# `"results": null` (or []) is what osv-scanner prints when it scanned no package at all: that is a tool error, never a pass.
# (A clean module also prints `[]`: the caller has already checked the scan log for the number of packages read.)
if not isinstance(results, list):
    print("[%s] TOOL ERROR: no packages scanned (osv-scanner printed no results list)" % sys.argv[2]); sys.exit(2)
found = []
try:
    for r in results:
        for p in r.get("packages") or []:
            for g in p.get("groups") or []:
                found.append((p["package"]["name"], p["package"]["version"], g.get("ids", [])))
except Exception as e:
    print("[%s] TOOL ERROR: unexpected osv-scanner output shape (%s)" % (sys.argv[2], e)); sys.exit(2)
for n, v, ids in found:
    print("OSV FAIL: %s %s: %s" % (n, v, ", ".join(ids)))
ids = sorted({i for _, _, l in found for i in l})
print("[%s] GATE %s (osv-scanner, any finding fails); ids: %s" % (sys.argv[2], "FAIL" if found else "PASS", " ".join(ids) or "none"))
sys.exit(1 if found else 0)
PY
}

if [ -n "$one_kind" ]; then
  [ -f "$one_file" ] || { echo "no such file: $one_file" >&2; exit 2; }
  one_file="$(cd "$(dirname "$one_file")" && pwd)/$(basename "$one_file")"   # cargo audit runs from node/: the path must not be relative
  case "$one_kind" in cargo) gate_cargo "$one_file"; exit $? ;; go) gate_go "$one_file"; exit $? ;; *) echo "kind must be cargo or go" >&2; exit 2 ;; esac
fi

[ -f "$list" ] || { echo "toolchain/audit_trees.txt is missing" >&2; exit 2; }
worst=0; n=0
while read -r kind path _ || [ -n "$kind" ]; do
  case "$kind" in ''|'#'*|exclude) continue ;; esac
  case "$path" in /*) full="$path" ;; *) full="$root/$path" ;; esac
  [ -f "$full" ] || { echo "[$path] TOOL ERROR: listed in toolchain/audit_trees.txt but not there" >&2; worst=2; continue; }
  n=$((n+1))
  case "$kind" in
    cargo) gate_cargo "$full" </dev/null ;;
    go)    gate_go "$full" </dev/null ;;
    *)     echo "toolchain/audit_trees.txt: unknown kind '$kind' for $path" >&2; worst=2; continue ;;
  esac
  rc=$?
  [ $rc -gt $worst ] && worst=$rc
done < "$list"
[ $n -gt 0 ] || { echo "toolchain/audit_trees.txt lists no tree" >&2; exit 2; }
case $worst in 0) echo "audit gate over $n trees: PASS" ;; 1) echo "audit gate over $n trees: FAIL" ;; *) echo "audit gate over $n trees: TOOL ERROR (never a pass)" ;; esac
exit $worst
