#!/usr/bin/env bash
# Story 16.23 (N-9, category 19): the test of the multi-tree advisory gate (testnet/scripts/audit_gate_trees.sh, list: toolchain/audit_trees.txt).
#
#   audit_gate_trees_test.sh            all four parts below (needs cargo-audit and osv-scanner on PATH, and the network)
#
#   (a) the unlisted-tree test: every tracked (or new, not ignored) Cargo.lock, go.mod, package-lock.json, requirements*.txt and Pipfile.lock must
#       be on a line of toolchain/audit_trees.txt, as a tree or as an `exclude` with a reason; a stray one in a scratch repository makes it FAIL;
#   (b) a positive control for EVERY listed tree: a COPY with a known-vulnerable dependency planted in it must FAIL the gate (exit 1, never 2)
#       and the output must NAME the advisory; then the REAL tree is judged on its own and must pass;
#   (c) the gate on an unreachable advisory database is exit 2 ("advisory database unavailable"), never a pass;
#   (d) the list's own shape (known kinds, every listed file exists, every exclude has a reason);
#   (e) the list-driven loop itself, on a stubbed osv-scanner: every listed tree is judged, the worst verdict wins, a missing file, an unknown kind
#       and an empty list are exit 2, and `--one` without operands is a usage error (no network).
#
# What is planted (chosen 2026-11-14; each is in the advisory database and is absent from the tree it is planted in, which (b) checks):
#   Rust, cargo-audit half: time 0.1.43            RUSTSEC-2020-0071 (a vulnerability, not a warning)
#   Rust, osv half:         hickory-resolver 0.26.1 GHSA-6f2x-v7q7-m7m5 (a GHSA with no RUSTSEC id, the case audit_gate_plant.sh `hickory` uses)
#   Go:                     golang.org/x/crypto v0.16.0 in place of the real requirement, the Terrapin advisory (GO-2023-2402 and its GHSA)
# Read-only on the tree: every plant is a copy in a temp directory.
set -uo pipefail
root="$(cd "$(dirname "$0")/../.." && pwd)"
list="$root/toolchain/audit_trees.txt"
gate="$root/testnet/scripts/audit_gate_trees.sh"
tmp="$(mktemp -d)"; trap 'rm -rf "$tmp"' EXIT
fails=0
ok()  { echo "  ok   $1"; }
bad() { echo "  FAIL $1" >&2; fails=$((fails+1)); }

# unlisted <repo-root> <list-file>: prints each unlisted manifest and each path listed twice (or as a tree AND an exclude); exit 1 if there is any.
unlisted() {
  python3 -I - "$1" "$2" <<'PY'
import re, subprocess, sys
repo, listfile = sys.argv[1], sys.argv[2]
seen, problems = {}, []
for line in open(listfile):
    t = line.split()
    if len(t) >= 2 and t[0] in ("cargo", "go", "exclude"):
        if t[1] in seen:
            problems.append("DUPLICATE TREE: %s is listed twice in toolchain/audit_trees.txt (as %s and as %s)" % (t[1], seen[t[1]], t[0]))
        seen[t[1]] = t[0]
files = subprocess.run(["git", "-C", repo, "ls-files", "-c", "-o", "--exclude-standard"], capture_output=True, text=True, check=True).stdout.split("\n")
pat = re.compile(r"(^|/)(Cargo\.lock|go\.mod|go\.work|package-lock\.json|yarn\.lock|pnpm-lock\.yaml|poetry\.lock|uv\.lock|Gemfile\.lock|composer\.lock|requirements[^/]*\.txt|Pipfile\.lock)$")
for f in files:
    if pat.search(f) and f not in seen:
        problems.append("UNLISTED TREE: %s is in neither the trees nor the excludes of toolchain/audit_trees.txt" % f)
for p in problems:
    print(p)
sys.exit(1 if problems else 0)
PY
}

echo "== (d) the list's shape"
n_trees=0
while read -r kind path reason || [ -n "$kind" ]; do
  case "$kind" in ''|'#'*) continue ;; esac
  case "$kind" in
    cargo|go) n_trees=$((n_trees+1)); [ -f "$root/$path" ] && ok "$kind $path exists" || bad "$kind $path is listed but missing" ;;
    exclude) [ -n "$reason" ] && [ -f "$root/$path" ] && ok "exclude $path (has a reason)" || bad "exclude $path: no reason, or the file is not there" ;;
    *) bad "unknown kind '$kind' ($path)" ;;
  esac
done < "$list"
[ "$n_trees" -ge 8 ] || bad "fewer than 8 trees listed ($n_trees): the list lost a tree"

echo "== (a) the unlisted-tree test"
if out="$(unlisted "$root" "$list")"; then ok "every tracked manifest is listed or excluded"; else bad "the real repository has an unlisted tree: $out"; fi
# the positive control of (a): a scratch repository with the real list and a stray Cargo.lock, a stray go.mod and a stray package-lock.json
sr="$tmp/scratch-repo"; mkdir -p "$sr/newcrate" "$sr/newmod" "$sr/web"
git -C "$sr" init -q
cp "$list" "$sr/audit_trees.txt"
: > "$sr/newcrate/Cargo.lock"; : > "$sr/newmod/go.mod"; : > "$sr/web/package-lock.json"
if out="$(unlisted "$sr" "$sr/audit_trees.txt")"; then bad "a stray Cargo.lock, go.mod and package-lock.json in a scratch repository were NOT noticed"
else
  for f in newcrate/Cargo.lock newmod/go.mod web/package-lock.json; do
    echo "$out" | grep -q "UNLISTED TREE: $f " && ok "the stray $f is named" || bad "the stray $f is not named in: $out"
  done
fi
printf 'cargo newcrate/Cargo.lock\ngo newmod/go.mod\nexclude web/package-lock.json a scratch exclusion\n' >> "$sr/audit_trees.txt"
if unlisted "$sr" "$sr/audit_trees.txt" >/dev/null; then ok "once listed or excluded, the strays pass (the test is not simply always red)"; else bad "listed strays still fail"; fi
# the other manifest kinds a future tree could bring, each planted alone in its own scratch repository
for m in yarn.lock pnpm-lock.yaml poetry.lock uv.lock Gemfile.lock composer.lock go.work requirements-dev.txt Pipfile.lock; do
  r2="$tmp/scratch-$m"; mkdir -p "$r2/sub"; git -C "$r2" init -q; cp "$list" "$r2/audit_trees.txt"; : > "$r2/sub/$m"
  if out="$(unlisted "$r2" "$r2/audit_trees.txt")"; then bad "a stray sub/$m was NOT noticed"; elif echo "$out" | grep -q "UNLISTED TREE: sub/$m "; then ok "the stray sub/$m is named"; else bad "sub/$m: wrong output: $out"; fi
done
# a path listed twice, or as a tree AND as an exclude
r3="$tmp/scratch-dup"; mkdir -p "$r3"; git -C "$r3" init -q; cp "$list" "$r3/audit_trees.txt"; printf 'cargo wallet/Cargo.lock\n' >> "$r3/audit_trees.txt"
if out="$(unlisted "$r3" "$r3/audit_trees.txt")"; then bad "wallet/Cargo.lock listed twice as a tree was not noticed"; elif echo "$out" | grep -q "DUPLICATE TREE: wallet/Cargo.lock"; then ok "a tree listed twice is named"; else bad "duplicate: wrong output: $out"; fi
printf 'exclude node/Cargo.lock a planted exclusion of a listed tree\n' >> "$r3/audit_trees.txt"
if out="$(unlisted "$r3" "$r3/audit_trees.txt")"; then bad "node/Cargo.lock both a tree and an exclude was not noticed"; elif echo "$out" | grep -q "DUPLICATE TREE: node/Cargo.lock .*as cargo and as exclude"; then ok "a path both a tree and an exclude is named"; else bad "tree+exclude: wrong output: $out"; fi
if out="$(unlisted "$root" "$list")"; then ok "the real list has no duplicate"; else bad "the real list: $out"; fi

echo "== (b) a positive control for every listed tree"
# plant <kind> <src> <dst> <case>: writes a copy of <src> with the planted dependency; exits 3 if the plant is already in the tree (not a control).
plant() {
  python3 -I - "$@" <<'PY'
import re, sys
kind, src, dst, case = sys.argv[1:5]
s = open(src).read()
if kind == "cargo":
    name, ver = {"time": ("time", "0.1.43"), "hickory": ("hickory-resolver", "0.26.1")}[case]
    if re.search(r'name = "%s"\nversion = "%s"' % (re.escape(name), re.escape(ver)), s):
        print("%s %s is already in the real tree: not a control" % (name, ver)); sys.exit(3)
    s += '\n[[package]]\nname = "%s"\nversion = "%s"\nsource = "registry+https://github.com/rust-lang/crates.io-index"\n' % (name, ver)
else:
    new, n = re.subn(r"golang\.org/x/crypto v[0-9.]+", "golang.org/x/crypto v0.16.0", s)
    if n != 1:
        print("go.mod has %d golang.org/x/crypto requirements, expected 1" % n); sys.exit(3)
    s = new
open(dst, "w").write(s)
PY
}
# control <kind> <file> <case> <advisory-id-that-must-be-named>
control() {
  local kind="$1" file="$2" case="$3" want="$4" d out rc
  d="$tmp/plant-$RANDOM"; mkdir -p "$d"
  local base; base="$(basename "$file")"
  plant "$kind" "$root/$file" "$d/$base" "$case" </dev/null || { bad "$file [$case]: could not plant"; return; }
  out="$(bash "$gate" --one "$kind" "$d/$base" 2>&1 </dev/null)"; rc=$?
  if [ $rc -eq 1 ] && echo "$out" | grep -q "$want"; then ok "$file [$case]: FAILS the gate, naming $want"
  else bad "$file [$case]: wanted exit 1 naming $want, got exit $rc: $(echo "$out" | head -3 | tr '\n' '|')"; fi
}
real_judged() {
  local kind="$1" file="$2" out rc
  out="$(bash "$gate" --one "$kind" "$root/$file" 2>&1 </dev/null)"; rc=$?
  if [ $rc -eq 0 ]; then ok "$file: the REAL tree is judged on its own and passes"; else bad "$file: the real tree does not pass the gate (exit $rc): $(echo "$out" | head -4 | tr '\n' '|')"; fi
}
while read -r kind path _ || [ -n "$kind" ]; do
  case "$kind" in cargo)
      control cargo "$path" time RUSTSEC-2020-0071
      control cargo "$path" hickory GHSA-6f2x-v7q7-m7m5
      real_judged cargo "$path" ;;
    go)
      control go "$path" x-crypto "GO-2023-2402"
      real_judged go "$path" ;;
    *) continue ;;
  esac
done < "$list"

echo "== (c) an unreachable advisory database is exit 2, never a pass"
for k in "cargo constants/Cargo.lock" "go circuits/plonk/go.mod"; do
  set -- $k
  out="$(HTTPS_PROXY=http://127.0.0.1:9 HTTP_PROXY=http://127.0.0.1:9 bash "$gate" --one "$1" "$root/$2" 2>&1)"; rc=$?
  if [ $rc -eq 2 ] && echo "$out" | grep -qi "advisory database unavailable\|TOOL ERROR"; then ok "$2: offline gives exit 2 ($(echo "$out" | grep -m1 -o 'TOOL ERROR[^(]*'))"
  else bad "$2: offline gave exit $rc: $(echo "$out" | head -3 | tr '\n' '|')"; fi
done
mkdir -p "$tmp/emptymod"; : > "$tmp/emptymod/go.mod"
out="$(bash "$gate" --one go "$tmp/emptymod/go.mod" 2>&1 </dev/null)"; rc=$?
if [ $rc -eq 2 ] && echo "$out" | grep -q "TOOL ERROR"; then ok "an empty go.mod (no packages scanned) is exit 2, never GATE PASS"; else bad "an empty go.mod gave exit $rc: $(echo "$out" | head -2 | tr '\n' '|')"; fi
out="$(bash "$gate" --no-fetch --one cargo "$root/constants/Cargo.lock" 2>&1)"; rc=$?
if [ $rc -eq 0 ] && echo "$out" | grep -q "NOT refreshed"; then ok "--no-fetch with a present database passes and says the database was not refreshed"; else bad "--no-fetch: exit $rc: $(echo "$out" | head -3 | tr '\n' '|')"; fi
out="$(CARGO_HOME="$tmp/empty-cargo-home" bash "$gate" --no-fetch --one cargo "$root/constants/Cargo.lock" 2>&1)"; rc=$?
if [ $rc -eq 2 ] && echo "$out" | grep -q "advisory database unavailable"; then ok "--no-fetch with NO database present is exit 2 (advisory database unavailable)"; else bad "--no-fetch without a database: exit $rc: $(echo "$out" | head -3 | tr '\n' '|')"; fi

echo "== (e) the list-driven loop judges EVERY listed tree and keeps the worst verdict (stubbed osv-scanner: no network)"
mkdir -p "$tmp/stub" "$tmp/lt/a" "$tmp/lt/bad" "$tmp/lt/c"
for d in a bad c; do printf 'module m\n\ngo 1.22\n' > "$tmp/lt/$d/go.mod"; done
cat > "$tmp/stub/osv-scanner" <<'STUB'
#!/bin/bash
cat >/dev/null          # drains stdin: a gate that does not give it </dev/null would eat the rest of the tree list here
f=""; while [ $# -gt 0 ]; do [ "$1" = "--lockfile" ] && f="$2"; shift; done
echo "Scanned $f file and found 1 package" >&2
case "$f" in *bad*) echo '{"results":[{"packages":[{"package":{"name":"x","version":"1"},"groups":[{"ids":["GO-2099-0001"]}]}]}]}'; exit 1 ;; *) echo '{"results":[]}'; exit 0 ;; esac
STUB
chmod +x "$tmp/stub/osv-scanner"
runlist() { AUDIT_TREES_LIST="$1" PATH="$tmp/stub:$PATH" bash "$gate" 2>&1 </dev/null; }
printf 'go %s/lt/a/go.mod\ngo %s/lt/c/go.mod\n' "$tmp" "$tmp" > "$tmp/list-pass"
out="$(runlist "$tmp/list-pass")"; rc=$?
[ $rc -eq 0 ] && echo "$out" | grep -q "audit gate over 2 trees: PASS" && ok "two clean trees: exit 0 and 'over 2 trees: PASS' (the loop did not stop after the first)" || bad "two clean trees: exit $rc: $(echo "$out" | tail -3 | tr '\n' '|')"
printf 'go %s/lt/bad/go.mod\ngo %s/lt/c/go.mod\n' "$tmp" "$tmp" > "$tmp/list-first-bad"
out="$(runlist "$tmp/list-first-bad")"; rc=$?
[ $rc -eq 1 ] && echo "$out" | grep -q "over 2 trees: FAIL" && echo "$out" | grep -q "lt/c/go.mod\] GATE PASS" && ok "a failing FIRST tree is exit 1, and the second is still judged" || bad "first tree bad: exit $rc: $(echo "$out" | tail -4 | tr '\n' '|')"
printf 'go %s/lt/a/go.mod\ngo %s/lt/bad/go.mod\ngo %s/lt/c/go.mod\n' "$tmp" "$tmp" "$tmp" > "$tmp/list-mid-bad"
out="$(runlist "$tmp/list-mid-bad")"; rc=$?
[ $rc -eq 1 ] && echo "$out" | grep -q "over 3 trees: FAIL" && ok "a failing MIDDLE tree is not masked by a later pass (exit 1, 3 trees)" || bad "middle tree bad: exit $rc: $(echo "$out" | tail -3 | tr '\n' '|')"
printf 'go %s/lt/a/go.mod\ngo %s/lt/not-there/go.mod\n' "$tmp" "$tmp" > "$tmp/list-missing"
out="$(runlist "$tmp/list-missing")"; rc=$?
[ $rc -eq 2 ] && ok "a listed file that is not there is exit 2, never a pass" || bad "missing listed file: exit $rc"
printf 'go %s/lt/a/go.mod\nrust %s/lt/c/go.mod\n' "$tmp" "$tmp" > "$tmp/list-kind"
out="$(runlist "$tmp/list-kind")"; rc=$?
[ $rc -eq 2 ] && ok "an unknown kind is exit 2" || bad "unknown kind: exit $rc"
printf '# nothing\nexclude foo/go.mod because\n' > "$tmp/list-empty"
out="$(runlist "$tmp/list-empty")"; rc=$?
[ $rc -eq 2 ] && echo "$out" | grep -q "lists no tree" && ok "a list with no tree is exit 2" || bad "empty list: exit $rc"
for bad_args in "--one" "--one go"; do
  out="$(bash "$gate" $bad_args 2>&1 </dev/null)"; rc=$?
  [ $rc -eq 2 ] && echo "$out" | grep -q "usage" && ok "'$bad_args' with its operands missing is a usage error (exit 2), not the whole gate" || bad "'$bad_args': exit $rc"
done

echo
if [ $fails -eq 0 ]; then echo "audit gate trees test: ALL PASSED ($n_trees trees, each with its positive controls)"; exit 0; fi
echo "audit gate trees test: $fails FAILED" >&2; exit 1
