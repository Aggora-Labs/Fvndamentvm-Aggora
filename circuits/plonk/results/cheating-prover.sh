#!/usr/bin/env bash
# Story 18.20 criterion 4 (D-831): THE CHEATING PROVER. `[CANDIDATE]`, test tooling only; nothing here clears I-9.
#
#   circuits/plonk/results/cheating-prover.sh [--build-only] [--keep]
#
# 1. Checks the repository's vendored tree against PLONK_VENDOR_TREE_SHA256 (toolchain/pins.env; the definition is the one toolchain/check.sh uses).
# 2. Copies the Go module (go.mod, go.sum, vendor, payment, payment2, srs, cmd/agc-cheat) to a SCRATCH directory OUTSIDE the repository and applies
#    circuits/plonk/results/cheating-prover.patch to the COPY's vendor/github.com/consensys/gnark (the solver records an unsatisfied constraint and
#    goes on; the quotient's remainder is dropped). The repository's vendor/ is never written.
# 3. Builds cmd/agc-cheat there with -tags agc_cheat (the untagged build refuses to start; the tagged one does not compile against the real vendor).
#    --build-only stops here: it shows the patch applies and the cheating prover compiles, and runs nothing.
# 4. Runs it for both circuits: every row of circuits/plonk/testdata/cheat_expect.json, the control (`valid`) first, under the REAL pinned proving keys
#    of $AGC_PLONK_DIR (default ~/.agc-plonk; each held to its pin and the vk to the committed circuits/plonk/vk file): forced-one.tsv, forced-two.tsv.
# 5. Asks gnark's UNPATCHED Verify, in the repository's own tree, for its verdict on every proof (`agc-plonk-oracle verify`): gnark-one.tsv,
#    gnark-two.tsv, and the table forced-proofs.tsv (circuit, tag, input, case, gnark verdict), from which testnet/results/story-18-20/forced-proofs.tsv
#    is filled by the records script.
# 6. Checks the repository's vendored tree again: it must not have moved.
#
# Output: $AGC_CHEAT_DIR if set (it must be outside the repository), else a new temporary directory; the last line printed is AGC_CHEAT_DIR=<dir>.
# Then: (cd circuits/plonk && AGC_CHEAT_DIR=<dir> go test ./cmd/agc-cheat -count=1 -run TestStory1820)
#       (cd plonk-verifier && AGC_CHEAT_DIR=<dir> cargo test --release --locked --offline --test story_18_20_cheating -- --include-ignored)
#       the first time with AGC_CHEAT_RECORD=1, which writes the Rust verifier's refusal names into testdata/cheat_expect.json (R1: exact afterwards).
# Exit: 0 when every forced proof is refused and both controls accepted, by agc-cheat in process and by gnark here;
#       1 on any TOOL failure: a build, key, file or patch problem, a crash of any step, a verdict missing or malformed, or a CONTROL (the honest
#         `valid` row) refused (the patch or the tool broke honest proving, so no refusal would mean anything); 2 on a usage error;
#       5 only when everything was written, nothing failed as a tool, and a FORCED (non-control) proof verified, in agc-cheat (its own exit 5) or
#         under gnark's unpatched Verify (step 5): a finding, R6, never a pass. A tool failure wins over a finding (exit 1, the finding still printed).
set -euo pipefail

BUILD_ONLY=0
KEEP=0
for a in "$@"; do
  case "$a" in
    --build-only) BUILD_ONLY=1 ;;
    --keep) KEEP=1 ;;
    *) echo "usage: $0 [--build-only] [--keep]" >&2; exit 2 ;;
  esac
done

HERE="$(cd "$(dirname "${BASH_SOURCE[0]}")" && pwd -P)"
PLONK="$(cd "$HERE/.." && pwd -P)"
ROOT="$(cd "$PLONK/../.." && pwd -P)"
PINS="$ROOT/toolchain/pins.env"
PATCH="$HERE/cheating-prover.patch"
export PATH="$HOME/toolchains/go/bin:$PATH" GOTOOLCHAIN=local GOFLAGS=-mod=vendor GOPROXY=off

fail() { echo "cheating-prover.sh: FAIL: $*" >&2; exit 1; }
[ -f "$PINS" ] || fail "no toolchain/pins.env at $PINS"
[ -f "$PATCH" ] || fail "no patch at $PATCH"
for tool in go patch sha256sum python3 find sort xargs; do command -v "$tool" >/dev/null || fail "$tool is not on PATH"; done

WANT="$(sed -n 's/^PLONK_VENDOR_TREE_SHA256=//p' "$PINS")"
[ -n "$WANT" ] || fail "PLONK_VENDOR_TREE_SHA256 is not in $PINS"
# The definition of toolchain/pins.env, exactly as toolchain/check.sh computes it.
vendor_tree() { (cd "$1" && find . -type f -print0 | LC_ALL=C sort -z | xargs -0 -r sha256sum | sha256sum | cut -d' ' -f1); }
check_repo_vendor() {
  local got
  got="$(vendor_tree "$PLONK/vendor")"
  [ "$got" = "$WANT" ] || fail "the repository's vendored tree ($1) is $got, pinned PLONK_VENDOR_TREE_SHA256=$WANT: it must never move"
}
check_repo_vendor "before"
BEFORE="$(vendor_tree "$PLONK/vendor")"

# A directory is refused if it is inside the repository (or inside any clone: an ancestor holding circuits/plonk/go.mod).
outside_repo() {
  local d
  d="$(realpath -m "$1")"
  case "$d/" in "$ROOT/"*) return 1 ;; esac
  while [ "$d" != "/" ]; do
    [ -f "$d/circuits/plonk/go.mod" ] && return 1
    d="$(dirname "$d")"
  done
  return 0
}

WORK="$(mktemp -d "${TMPDIR:-/tmp}/agc-cheat-build.XXXXXX")"
outside_repo "$WORK" || fail "the scratch directory $WORK is inside a repository: set TMPDIR to a directory outside it"
cleanup() {
  local st=$?
  if [ "$KEEP" = 1 ]; then echo "scratch copy kept: $WORK" >&2; else rm -rf "$WORK"; fi
  # the repository's tree is checked on every exit, success or not
  [ "$(vendor_tree "$PLONK/vendor")" = "$WANT" ] || { echo "cheating-prover.sh: FAIL: the repository's vendored tree MOVED" >&2; exit 1; }
  exit $st
}
trap cleanup EXIT

# 2. the scratch copy, then the patch on the COPY only
COPY="$WORK/circuits/plonk"
mkdir -p "$COPY/cmd"
cp -a "$PLONK/go.mod" "$PLONK/go.sum" "$COPY/"
for d in vendor payment payment2 srs; do cp -a "$PLONK/$d" "$COPY/$d"; done
cp -a "$PLONK/cmd/agc-cheat" "$COPY/cmd/agc-cheat"
[ "$(vendor_tree "$COPY/vendor")" = "$WANT" ] || fail "the scratch copy of vendor/ is not the pinned tree"
GNARK="$COPY/vendor/github.com/consensys/gnark"
patch -p1 --batch --forward --quiet -d "$GNARK" < "$PATCH" || fail "the patch does not apply to the scratch copy of gnark v0.16.4"
PATCHED="$(vendor_tree "$COPY/vendor")"
[ "$PATCHED" != "$WANT" ] || fail "the patch changed nothing in the scratch copy"
check_repo_vendor "after patching the copy"

# 3. the cheating build
BIN="$WORK/agc-cheat"
(cd "$COPY" && go build -tags agc_cheat -trimpath -o "$BIN" ./cmd/agc-cheat) || fail "the cheating prover does not build in the patched copy"
BIN_SUM="$(sha256sum "$BIN" | cut -d' ' -f1)"
echo "built the cheating prover in the patched scratch copy: $BIN (sha256 $BIN_SUM); the copy's vendor tree is $PATCHED, the repository's is still $WANT"
if [ "$BUILD_ONLY" = 1 ]; then
  echo "--build-only: nothing run"
  exit 0
fi

# 4. the forced proofs, the control first
OUT="${AGC_CHEAT_DIR:-}"
if [ -z "$OUT" ]; then OUT="$(mktemp -d "${TMPDIR:-/tmp}/agc-cheat.XXXXXX")"; fi
outside_repo "$OUT" || fail "AGC_CHEAT_DIR=$OUT is inside the repository: forced proofs are never committed"
mkdir -p "$OUT"
OUT="$(cd "$OUT" && pwd -P)"
FINDING=0
for c in one two; do
  st=0
  "$BIN" -circuit "$c" -out "$OUT" -expect "$PLONK/testdata/cheat_expect.json" -testdata "$PLONK/testdata" -pins "$PINS" -vkdir "$PLONK/vk" || st=$?
  case "$st" in
    0) ;;
    5) FINDING=1 ;;
    *) fail "agc-cheat -circuit $c exited $st" ;;
  esac
done

# 5. gnark's verdict, from the repository's own (unpatched) tree
for c in one two; do
  vk="vk/agc_payment.vk"; [ "$c" = two ] && vk="vk/agc_payment2.vk"
  (cd "$PLONK" && go run ./cmd/agc-plonk-oracle verify -circuit "$c" -vk "$vk") < "$OUT/forced-$c.tsv" > "$OUT/gnark-$c.tsv" \
    || fail "agc-plonk-oracle verify -circuit $c failed"
done
# The table step's own exit: 0 every verdict as the table says; 5 a FINDING (a forced, non-control row that gnark ACCEPTS) and nothing else wrong;
# any other status (1 from the checks below, or a Python crash, a missing or malformed file) is a TOOL failure, never a finding.
st=0
python3 -I - "$PLONK/testdata/cheat_expect.json" "$OUT" <<'PY' || st=$?
import json, os, sys
table, out = sys.argv[1], sys.argv[2]
rows = json.load(open(table))["rows"]
verdict = {}
tool = []      # the run cannot be trusted: exit 1
findings = []  # a forced proof gnark accepts: exit 5
for c in ("one", "two"):
    for n, line in enumerate(open(os.path.join(out, "gnark-%s.tsv" % c)), 1):
        f = line.rstrip("\n").split("\t")
        if len(f) != 2 or f[1] not in ("accept", "refuse"):
            tool.append("gnark-%s.tsv:%d: not `name<TAB>accept|refuse`: %r" % (c, n, line))
            continue
        if (c, f[0]) in verdict:
            tool.append("gnark-%s.tsv:%d: %s has a second verdict" % (c, n, f[0]))
        verdict[(c, f[0])] = f[1]
named = set()
with open(os.path.join(out, "forced-proofs.tsv"), "w") as f:
    f.write("circuit\ttag\tinput\tcase\tgnark\n")
    for r in rows:
        key = (r["circuit"], r["case"])
        named.add(key)
        v = verdict.get(key, "missing")
        f.write("%s\t%s\t%s\t%s\t%s\n" % (r["circuit"], r["tag"], r["input"] or "-", r["case"], v))
        rid = "%s %s (%s)" % (r["circuit"], r["case"], r["tag"])
        if v == "missing":
            tool.append("%s: gnark gave no verdict for it" % rid)
        elif r["tag"] == "control" or r["expect"] == "accept":
            if v != "accept":
                tool.append("%s: the CONTROL (an honest witness through the patched prover) is refused by gnark: the tool or the patch is broken" % rid)
        elif v == "accept":
            findings.append("%s: FINDING (R6): gnark ACCEPTS a forced proof of a FALSE witness" % rid)
for c, name in sorted(set(verdict) - named):
    tool.append("gnark-%s.tsv: a verdict for %s, which the table does not name" % (c, name))
for m in tool + findings:
    print("cheating-prover.sh: " + m, file=sys.stderr)
print("forced-proofs.tsv: %d rows, %d findings, %d tool failures" % (len(rows), len(findings), len(tool)))
sys.exit(1 if tool else 5 if findings else 0)
PY
case "$st" in
  0) ;;
  5) FINDING=1 ;;
  *) fail "the verdict table step exited $st: a tool failure (a crash, a missing or malformed verdict, or a refused control), not a finding: see the lines above" ;;
esac

# the run's own record (R2): what made the files, where, when
{
  echo "story=18.20 criterion=4"
  echo "commit=$(git -C "$ROOT" rev-parse HEAD 2>/dev/null || echo unknown)"
  echo "tree_dirty=$(git -C "$ROOT" status --porcelain 2>/dev/null | wc -l | tr -d ' ')"
  echo "date_utc=$(date -u +%Y-%m-%dT%H:%M:%SZ)"
  echo "machine=$(uname -srm)"
  echo "cpu=$(sed -n 's/^model name[[:space:]]*: //p' /proc/cpuinfo 2>/dev/null | head -1)"
  echo "go=$(go version)"
  echo "patch_sha256=$(sha256sum "$PATCH" | cut -d' ' -f1)"
  echo "agc_cheat_sha256=$BIN_SUM"
  echo "vendor_tree_repository=$BEFORE"
  echo "vendor_tree_patched_copy=$PATCHED"
  echo "keys=${AGC_PLONK_DIR:-$HOME/.agc-plonk}"
} > "$OUT/run.txt"

check_repo_vendor "after"
echo "the repository's vendored tree is unchanged: $WANT"
if [ "$FINDING" = 1 ]; then
  echo "cheating-prover.sh: FINDING (R6): a FORCED proof verified (in agc-cheat or under gnark): see the lines above and $OUT/forced-proofs.tsv" >&2
  echo "AGC_CHEAT_DIR=$OUT"
  exit 5
fi
echo "AGC_CHEAT_DIR=$OUT"
