#!/usr/bin/env bash
# Story 7.4a (D-214 section 4, D-215 item 5): ONE command that rebuilds or verifies every genesis-frozen input from its named source,
# deterministically, and NEVER writes over a committed artifact: every rebuild goes to a scratch directory and is compared.
#
#   genesis/build.sh                 everything, including the verification key (needs the pinned Go and the Ignition files: circuits/plonk/check.sh)
#   genesis/build.sh --no-vk         the verification key is not rebuilt (CI: the vk has its own job); the LAST LINE says so
#   genesis/build.sh --no-toolchain-check
#                                    do not fail on a toolchain mismatch (a developer machine); the LAST LINE says so
#   genesis/build.sh --anchor-check <network> <file>
#                                    step 5b alone, on one file (`timestamp = <unix seconds>`, then the not-before text): what the
#                                    test `genesis_anchor_check` runs against its fixtures
#   genesis/build.sh --anchor-step <dir>
#                                    step 5b's loop alone, over <dir>/{mainnet,testnet,localnet}.txt (the same test runs it)
#   genesis/build.sh --freeze <network>
#                                    (Story 1.28, D-919, D-921 item 2) a FREEZE build of <network>: it REFUSES --no-vk, --no-toolchain-check and an
#                                    externally set AGC_GENESIS_INNER (in the outer call, first, before any work), then runs the freeze gate for <network>
#                                    (REFUSES while a Foundation or founder SLH-DSA half or the city key table is a known placeholder), then the whole build
#   genesis/build.sh --freeze-gate <network>
#                                    the gate alone (what the manual CI job `freeze` runs): exit 0 `clean` / `not applicable`, exit 1 naming each placeholder
#   genesis/build.sh --freeze-flags-check <network> [flags]    the refusals alone
#   genesis/build.sh --freeze-check <network> <file>           the judge on one report; --freeze-step <dir> <network|none>: step 5c's loop
#
# What it does, in order:
#   1. toolchain/check.sh (H-4).
#   2. Each input: rebuild into a scratch copy and compare, or run its documented verify command, then `sha256sum -c`
#        k table .......... gen_k_table                               city permutation .. gen_city_permutation
#        roster ........... Resources/verify.sh                       city key tables ... Resources/build_*_city_keys.py --verify
#        verification keys  circuits/plonk/vk/agc_payment.vk and (Story 14.8a) agc_payment2.vk against their pins; rebuilt by circuits/plonk/check.sh
#   3. Renders genesis/MANIFEST.<network>.inputs and MANIFEST.derived into a scratch directory and compares them, and MANIFEST.sha256.
#   4. Runs the Rust drift tests (the manifest, the genesis hashes, genesis_allocates_nothing) and kat_independent.py --check.
#   5. Prints each artifact's sha256 and each network's digest.
#   5b. (Story 17.25, D-828) The anchor check, for each network: the not-before text and the genesis timestamp are written out FROM THE
#      BUILT GENESIS by a tari_core test (never re-typed). ENFORCED exactly when the text carries an anchor line
#      `NOT-BEFORE: <RFC 3339 instant>`: |genesis timestamp - instant| <= ANCHOR_MAX_SKEW_SECS. SKIPPED, with a printed line, when it
#      carries none. Its lines are compared between the two runs like the rest, and printed after them; they are kept OUT of the text
#      step 6 hashes, so that hash moves only when an artifact, a digest or a G does.
#   5c. (Story 1.28, D-919) The freeze gate, for each network: whether the Foundation signer's and the founder key's SLH-DSA halves and the city key
#      table are KNOWN PLACEHOLDERS, read from the COMPILED constants (a tari_core test writes the report; the manifest has no line for the founder
#      key). A VERDICT only here (`refused if frozen`); `--freeze <network>` is what refuses. Kept OUT of the text step 6 hashes, like 5b.
#      LocalNet is exempt by network. The gate recognises the placeholders this repository makes; it cannot know that a key is held.
#   6. Runs itself twice and diffs the two outputs (determinism).
# It runs no `git`, fetches nothing from the network, and writes only under a scratch directory.
# DRAFT [CANDIDATE]: nothing here is a published genesis. Story 7.4b records the final hashes. Nothing clears I-9.
set -euo pipefail

# Step 5b's limit, inclusive: how far the genesis timestamp may lie from the instant the not-before text anchors it to. One hour: a launch
# can be announced and stamped within the same hour. It bounds the stamp against the ANNOUNCED instant only: the check reads no clock, so it
# cannot bound the gap to the real launch, which is what a prepared miner back-dates into; a whole hour of that gap is not free
# (docs/security/launch-security.md Part E).
ANCHOR_MAX_SKEW_SECS=3600

# anchor_check <network> <file>: line 1 of <file> is `timestamp = <unix seconds>`, the rest is the not-before text. It reads no clock, no
# time zone of this machine and nothing but <file>. A near-miss FAILS instead of being skipped: a line that starts with the words `not
# before` in any case, with or without a colon; anywhere in a line, the words followed by `:` or `=`, or by a `YYYY-M-D` style date that
# starts within 20 characters of them; and a second anchor line. Not caught: look-alike letters of other alphabets, the words mid-line with
# neither a separator nor such a date that close, and the two words split over two lines or by a character outside the separator class.
anchor_check() {
  python3 -I - "$1" "$2" "$ANCHOR_MAX_SKEW_SECS" <<'PY'
import datetime as dt
import re
import sys

network, path, limit = sys.argv[1], sys.argv[2], int(sys.argv[3])


def fail(why):
    sys.exit(f"genesis/build.sh: FAIL: anchor check for {network}: {why}")


try:
    with open(path, "rb") as f:
        first, sep, text = f.read().decode("utf-8").partition("\n")
except (OSError, UnicodeDecodeError) as e:
    fail(f"cannot read the extracted genesis: {e}")
m = re.fullmatch(r"timestamp = ([0-9]{1,12})", first)
if not m or not sep or not text.strip():
    fail("the input is not a `timestamp = <unix seconds>` line followed by a not-before text")
stamp = int(m.group(1))

words = r"not[\s_.\u2010-\u2015\u2212-]*before"
anchors = []
for line in text.split("\n"):
    if line.startswith("NOT-BEFORE:"):
        anchors.append(line)
    elif re.match(rf"\W*{words}", line, re.IGNORECASE) or re.search(
        rf"{words}(?:\s*[:=\uff1a]|.{{0,20}}?[0-9]{{4}}-[0-9])", line, re.IGNORECASE
    ):
        fail(f"a line looks like an anchor but is not one (it must START with `NOT-BEFORE: `): {line!r}")
if not anchors:
    print(f"anchor check skipped for {network}: no NOT-BEFORE line in the not-before text (B1)")
    sys.exit(0)
if len(anchors) > 1:
    fail(f"{len(anchors)} NOT-BEFORE lines; there is at most one")

shape = r"NOT-BEFORE: ([0-9]{4})-([0-9]{2})-([0-9]{2})T([0-9]{2}):([0-9]{2}):([0-9]{2})(?:Z|([+-])([01][0-9]|2[0-3]):([0-5][0-9]))"
m = re.fullmatch(shape, anchors[0])
if not m:
    fail(f"malformed NOT-BEFORE instant (RFC 3339, whole seconds, `Z` or an offset): {anchors[0]!r}")
sign, hours, minutes = m.group(7), m.group(8), m.group(9)
offset = dt.timedelta(hours=int(hours or 0), minutes=int(minutes or 0))
if sign == "-":
    offset = -offset
try:
    local = dt.datetime(*(int(m.group(i)) for i in range(1, 7)), tzinfo=dt.timezone(offset))
except ValueError as e:
    fail(f"malformed NOT-BEFORE instant ({e}): {anchors[0]!r}")
instant = (local - dt.datetime(1970, 1, 1, tzinfo=dt.timezone.utc)) // dt.timedelta(seconds=1)
gap = stamp - instant
if abs(gap) > limit:
    fail(f"the genesis timestamp {stamp} is {gap:+d} s from the NOT-BEFORE instant {instant}; at most {limit} s either way")
print(f"anchor check passed for {network}: the genesis timestamp is {gap:+d} s from the NOT-BEFORE instant (limit {limit} s)")
PY
}

ANCHOR_NETWORKS=(mainnet testnet localnet)

# anchor_step <dir>: step 5b's loop over <dir>/<network>.txt. Non-zero if any network's file is missing or its check fails.
anchor_step() {
  local n line
  for n in "${ANCHOR_NETWORKS[@]}"; do
    [ -s "$1/$n.txt" ] || { echo "genesis/build.sh: FAIL: anchor check for $n: nothing was extracted from the built genesis" >&2; return 1; }
    line="$(anchor_check "$n" "$1/$n.txt")" || return 1
    echo "   $line"
  done
}

# anchor_verdicts <log>: non-zero unless <log> holds a verdict for each network. A build whose step 5b printed none for a network did not
# check it (two identical empty logs would pass the outer call's comparison).
anchor_verdicts() {
  local n
  for n in "${ANCHOR_NETWORKS[@]}"; do
    grep -Eq "anchor check (passed|skipped) for $n:" "$1" || { echo "genesis/build.sh: FAIL: step 5b gave no anchor verdict for $n" >&2; return 1; }
  done
}

# ---- Story 1.28 (D-919, D-921 item 2): the freeze gate ----------------------------------------------------------------------------
# freeze_check <network> <file>: the judge, on one report written by the tari_core test `story_1_28_the_extraction_writes_one_file_per_network`
# from the COMPILED constants. Exit 0: `freeze gate for <network>: clean` (or `not applicable` for localnet, exempt by network). Exit 1: each placeholder
# on its own stderr line, `genesis/build.sh: FAIL: freeze gate for <network>: ...`. Exit 2: the report itself is unreadable, empty, missing a line, has a
# malformed or unknown line or an unknown word (fail closed: a broken gate is never a clean one). Reads no clock and nothing but <file>.
freeze_check() {
  python3 -I - "$1" "$2" <<'PY'
import re
import sys

network, path = sys.argv[1], sys.argv[2]
if network not in ("mainnet", "testnet", "localnet"):
    sys.exit(2)
if network == "localnet":
    print("freeze gate for localnet: not applicable (LocalNet's keys are published or placeholders on purpose: exempt by network)")
    sys.exit(0)
PREFIX = f"genesis/build.sh: FAIL: freeze gate for {network}:"


def fail(why):
    print(f"{PREFIX} {why}", file=sys.stderr)
    sys.exit(2)


try:
    with open(path, "rb") as f:
        text = f.read().decode("utf-8")
except (OSError, UnicodeDecodeError) as e:
    fail(f"cannot read the report of the compiled constants: {e}")
if not text.strip():
    fail("the report of the compiled constants is empty (nothing was extracted)")

values = {}
for line in text.split("\n"):
    if line == "":
        continue
    m = re.fullmatch(r"([a-z0-9_.]+) = (.*)", line)
    if not m:
        fail(f"malformed line (it must be `name = value`): {line!r}")
    if m.group(1) in values:
        fail(f"the line `{m.group(1)}` appears twice")
    values[m.group(1)] = m.group(2)


def need(name):
    if name not in values:
        fail(f"missing line `{name}`")
    return values[name]


def count(name):
    v = need(name)
    if not re.fullmatch(r"[0-9]{1,6}", v):
        fail(f"`{name}` is not a count: {v!r}")
    return int(v)


WORDS = ("placeholder", "all-zero", "not-a-known-placeholder")


def half(name):
    v = need(name)
    if v not in WORDS:
        fail(f"`{name}` holds an unknown word {v!r} (one of {', '.join(WORDS)})")
    return v


if need("network") != network:
    fail(f"the report is for {values['network']!r}, not {network!r}")
known = {"network"}
f_count = count("foundation.signer.count")
if f_count == 0:
    fail("the report holds zero Foundation signers (a chain with none can never pay)")
known.add("foundation.signer.count")
foundation = []
for i in range(f_count):
    foundation.append(half(f"foundation.signer.{i}.slh_half"))
    known.add(f"foundation.signer.{i}.slh_half")
f_label = need("foundation.signer.status_label")
known.add("foundation.signer.status_label")
d_count = count("founder.count")
if d_count == 0:
    fail("the report holds no founder checkpoint key (a chain with none can never be checkpointed or re-keyed)")
known.add("founder.count")
founder = []
for i in range(d_count):
    founder.append(half(f"founder.{i}.slh_half"))
    known.add(f"founder.{i}.slh_half")
rows = count("city.rows")
ph = count("city.rows_placeholder")
zero = count("city.rows_all_zero")
c_label = need("city.status_label")
known |= {"city.rows", "city.rows_placeholder", "city.rows_all_zero", "city.status_label"}
if rows == 0:
    fail("the report holds no city key row")
if rows != 28414:
    fail(f"city.rows is {rows}, not the frozen roster's 28414 (a truncated or substituted table)")
if ph + zero > rows:
    fail(f"city.rows_placeholder ({ph}) and city.rows_all_zero ({zero}) exceed city.rows ({rows})")
extra = sorted(set(values) - known)
if extra:
    fail(f"unknown line `{extra[0]}`")
if not f_label.strip() or not c_label.strip():
    fail("a status label is empty")

story = {"mainnet": "Story 23.9", "testnet": "Story 6.7 (TestNet shares MainNet's placeholder table until it gives TestNet its own; Story 23.9 is MainNet's)"}[network]
finds = []
what = {"placeholder": "the placeholder (SHA-256 of a public label; nobody holds a secret for it)", "all-zero": "all zero (a placeholder passing as a key)"}
for i, v in enumerate(foundation):
    if v != "not-a-known-placeholder":
        finds.append(f"Foundation signer {i}: its SLH-DSA half is {what[v]}, so no Foundation payment can ever be signed; epics.md Story 23.8 replaces it")
for i, v in enumerate(founder):
    if v != "not-a-known-placeholder":
        finds.append(f"founder checkpoint key {i}: its SLH-DSA half is {what[v]}, so no checkpoint or city re-key can ever be signed; epics.md Story 23.8 replaces it")
if ph:
    finds.append(f"city key table: {ph} of {rows} rows hold the placeholder SLH-DSA half (SHA-256 of a public label), so no award can ever be signed for them; {story} replaces it")
if zero:
    finds.append(f"city key table: {zero} of {rows} rows are all-zero (a placeholder passing as a key); {story} replaces it")
f_bad = any(v != "not-a-known-placeholder" for v in foundation)
c_bad = ph + zero > 0
f_says = "placeholder" in f_label.lower()
c_says = "placeholder" in c_label.lower()
if f_bad and not f_says:
    finds.append(f"the Foundation signer's label and the key disagree: a half is a placeholder but the manifest label says nothing of it ({f_label!r})")
if not f_bad and f_says:
    finds.append(f"the Foundation signer's manifest label still says PLACEHOLDER but no half is a known placeholder: the manifest is stale (re-render with genesis/render.sh)")
if c_bad and not c_says:
    finds.append(f"the city key table's label and the table disagree: rows are placeholders but the manifest label says nothing of it ({c_label!r})")
if not c_bad and c_says:
    finds.append(f"the city key table's manifest label still says PLACEHOLDER but no row is a known placeholder: the manifest is stale (re-render with genesis/render.sh)")
if finds:
    for f in finds:
        print(f"{PREFIX} {f}", file=sys.stderr)
    sys.exit(1)
print(f"freeze gate for {network}: clean")
PY
}

FREEZE_NETWORKS=(mainnet testnet localnet)

# freeze_step <dir> <network|none>: step 5c's loop over <dir>/<network>.txt. A refused network is a VERDICT (`refused if frozen`, with each finding) and
# fails the step only when it is the SELECTED network; a missing file or an unreadable report fails it for any network (a broken gate is not a clean one).
freeze_step() {
  local n out rc
  for n in "${FREEZE_NETWORKS[@]}"; do
    [ -s "$1/$n.txt" ] || { echo "genesis/build.sh: FAIL: freeze gate for $n: nothing was extracted from the compiled constants" >&2; return 1; }
  done
  for n in "${FREEZE_NETWORKS[@]}"; do
    rc=0
    out="$(freeze_check "$n" "$1/$n.txt" 2>&1)" || rc=$?
    case "$rc" in
      0) echo "   $out" ;;
      1)
        if [ "$n" = "$2" ]; then
          printf '%s\n' "$out" >&2
          return 1
        fi
        echo "   freeze gate for $n: refused if frozen"
        printf '%s\n' "$out" | sed "s|^genesis/build.sh: FAIL: freeze gate for $n: |      |"
        ;;
      *) printf '%s\n' "$out" >&2; echo "genesis/build.sh: FAIL: freeze gate for $n: the report could not be judged" >&2; return 1 ;;
    esac
  done
}

# freeze_verdicts <log>: non-zero unless <log> holds a verdict for each network (two identical empty logs would pass the outer call's comparison).
freeze_verdicts() {
  local n
  for n in "${FREEZE_NETWORKS[@]}"; do
    grep -Eq "freeze gate for $n: (clean|not applicable|refused if frozen)" "$1" || { echo "genesis/build.sh: FAIL: step 5c gave no freeze verdict for $n" >&2; return 1; }
  done
}

# freeze_refusals <network> [flags...]: D-921 item 2. A freeze build is a FULL build: it refuses --no-vk (the verification key is not rebuilt),
# --no-toolchain-check (the toolchain is not checked) and an AGC_GENESIS_INNER that the outer call did not set (it skips the outer determinism diff;
# the outer call tells its own inner runs by AGC_GENESIS_OUTER_PID, its pid, equal to their parent's). Each refusal is its own stderr line; non-zero
# if any. AGC_SKIP_PLONK is refused too: toolchain/check.sh leaves checks out under it. A relaxation is Story 1.12's to rule, and is not built here.
freeze_refusals() {
  local bad=0 a
  shift
  for a in "$@"; do
    case "$a" in
      --no-vk) echo "genesis/build.sh: FAIL: a freeze build refuses --no-vk: the verification key is not rebuilt" >&2; bad=1 ;;
      --no-toolchain-check) echo "genesis/build.sh: FAIL: a freeze build refuses --no-toolchain-check: the toolchain is not checked" >&2; bad=1 ;;
    esac
  done
  if [ -n "${AGC_GENESIS_INNER:-}" ] && [ "${AGC_GENESIS_OUTER_PID:-}" != "$PPID" ]; then
    echo "genesis/build.sh: FAIL: a freeze build refuses an externally set AGC_GENESIS_INNER: it skips the outer determinism diff" >&2
    bad=1
  fi
  if [ -n "${AGC_SKIP_PLONK:-}" ]; then
    echo "genesis/build.sh: FAIL: a freeze build refuses AGC_SKIP_PLONK: the Go binary, the setup files and the prover are not checked" >&2
    bad=1
  fi
  [ "$bad" = 0 ]
}

# freeze_gate <network>: the gate alone. One cargo test writes the report from the compiled constants; the judge reads it. Builds nothing else and reads
# no verification key, so --no-vk is not a refusal here.
freeze_gate() {
  local d rc=0
  d="$(mktemp -d)"
  trap 'rm -rf "$d"; exit 130' INT TERM
  if ! (cd "$root/node" && AGC_GENESIS_FREEZE_WRITE="$d" cargo test --locked --release -p tari_core --lib -- --test-threads=1 story_1_28_the_extraction_writes_one_file_per_network) > "$d/cargo.log" 2>&1; then
    cat "$d/cargo.log" >&2
    rm -rf "$d"; trap - INT TERM
    echo "genesis/build.sh: FAIL: freeze gate for $1: the extraction from the compiled constants did not build or run" >&2
    return 1
  fi
  [ -s "$d/$1.txt" ] || { rm -rf "$d"; trap - INT TERM; echo "genesis/build.sh: FAIL: freeze gate for $1: nothing was extracted from the compiled constants" >&2; return 1; }
  freeze_check "$1" "$d/$1.txt" || rc=$?
  rm -rf "$d"; trap - INT TERM
  return "$rc"
}

# throwaway_step <dir> (Story 26.4, DW-2337): MainNet's and TestNet's city tables in <dir> against <dir>/throwaway-city-tables.sha256. Exit non-zero if a
# table, or one of its rows, is listed, or holds a published LocalNet key, or the list cannot be judged. `--throwaway-step <dir>` runs it alone: what the self-test drives on copies.
throwaway_step() {
  python3 -I "$root/toolchain/refuse_throwaway_tables.py" "$1/throwaway-city-tables.sha256" "$1/city-signing-keys-localnet.bin" "$1/city-signing-keys.bin" "$1/city-signing-keys-testnet.bin"
}

freeze_network_ok() { case "${1:-}" in mainnet|testnet|localnet) return 0 ;; *) return 1 ;; esac; }

root="$(cd "$(dirname "${BASH_SOURCE[0]}")/.." && pwd)"
self="$root/genesis/build.sh"
if [ "${1:-}" = --throwaway-step ]; then
  [ "$#" = 2 ] || { echo "usage: $0 --throwaway-step <dir>" >&2; exit 2; }
  throwaway_step "$2" || exit 1
  exit 0
fi
if [ "${1:-}" = --anchor-check ]; then
  [ "$#" = 3 ] || { echo "usage: $0 --anchor-check <network> <file>" >&2; exit 2; }
  anchor_check "$2" "$3"
  exit 0
fi
if [ "${1:-}" = --anchor-step ]; then
  [ "$#" = 2 ] || { echo "usage: $0 --anchor-step <dir>" >&2; exit 2; }
  anchor_step "$2" || exit 1
  exit 0
fi
if [ "${1:-}" = --anchor-verdicts ]; then
  [ "$#" = 2 ] || { echo "usage: $0 --anchor-verdicts <log>" >&2; exit 2; }
  anchor_verdicts "$2" || exit 1
  exit 0
fi
if [ "${1:-}" = --freeze-check ]; then
  [ "$#" = 3 ] && freeze_network_ok "$2" || { echo "usage: $0 --freeze-check <mainnet|testnet|localnet> <file>" >&2; exit 2; }
  rc=0; freeze_check "$2" "$3" || rc=$?
  exit "$rc"
fi
if [ "${1:-}" = --freeze-step ]; then
  { [ "$#" = 3 ] && { freeze_network_ok "$3" || [ "$3" = none ]; }; } || { echo "usage: $0 --freeze-step <dir> <mainnet|testnet|localnet|none>" >&2; exit 2; }
  freeze_step "$2" "$3" || exit 1
  exit 0
fi
if [ "${1:-}" = --freeze-gate ]; then
  freeze_network_ok "${2:-}" || { echo "usage: $0 --freeze-gate <mainnet|testnet|localnet> [--no-vk] [--no-toolchain-check]" >&2; exit 2; }
  freeze_gate "$2" || exit 1
  exit 0
fi
if [ "${1:-}" = --freeze-flags-check ]; then
  freeze_network_ok "${2:-}" || { echo "usage: $0 --freeze-flags-check <mainnet|testnet|localnet> [flags]" >&2; exit 2; }
  freeze_refusals "${@:2}" || exit 1
  echo "freeze flags for $2: ok"
  exit 0
fi
no_vk=0
no_tc=0
freeze=""
usage() {
  echo "usage: $0 [--no-vk] [--no-toolchain-check] [--freeze <network>] | --anchor-check <network> <file> | --anchor-step <dir> | --anchor-verdicts <log> | --freeze-gate <network> | --freeze-flags-check <network> [flags] | --freeze-check <network> <file> | --freeze-step <dir> <network|none>" >&2
  exit 2
}
while [ "$#" -gt 0 ]; do
  case "$1" in
    --no-vk) no_vk=1 ;;
    --no-toolchain-check) no_tc=1 ;;
    --freeze) [ "$#" -ge 2 ] && freeze_network_ok "$2" || usage; freeze="$2"; shift ;;
    *) usage ;;
  esac
  shift
done
flags=()
[ "$no_vk" = 1 ] && flags+=(--no-vk)
[ "$no_tc" = 1 ] && flags+=(--no-toolchain-check)

# Story 1.28 (D-921 item 2): the freeze refusals are the outer call's FIRST act on `--freeze`: no gate, no cargo run and no inner run precedes them.
if [ -n "$freeze" ]; then
  freeze_refusals "$freeze" ${flags[@]+"${flags[@]}"} || exit 1
fi

die() { echo "genesis/build.sh: FAIL: $*" >&2; exit 1; }
last_line() {
  local l="genesis/build.sh: OK"
  [ "$no_tc" = 1 ] && l="$l; TOOLCHAIN NOT CHECKED"
  [ "$no_vk" = 1 ] && l="$l; VERIFICATION KEY NOT REBUILT"
  echo "$l"
}

# ---- the outer call: run the inner build twice and diff (step 6) -------------------------------------------------------------
if [ -z "${AGC_GENESIS_INNER:-}" ]; then
  outer="$(mktemp -d)"
  trap 'rm -rf "$outer"' EXIT
  # Story 1.28: a freeze build judges its network before it spends the build; a refusal here costs one compile, not an hour.
  if [ -n "$freeze" ]; then
    freeze_gate "$freeze" || exit 1
  fi
  AGC_GENESIS_INNER=1 AGC_GENESIS_OUTER_PID="$$" AGC_GENESIS_ANCHOR_LOG="$outer/anchor1.txt" AGC_GENESIS_FREEZE_LOG="$outer/freeze1.txt" "$self" ${flags[@]+"${flags[@]}"} > "$outer/run1.txt" || { cat "$outer/run1.txt"; die "the first run failed"; }
  AGC_GENESIS_INNER=1 AGC_GENESIS_OUTER_PID="$$" AGC_GENESIS_ANCHOR_LOG="$outer/anchor2.txt" AGC_GENESIS_FREEZE_LOG="$outer/freeze2.txt" "$self" ${flags[@]+"${flags[@]}"} > "$outer/run2.txt" || { cat "$outer/run2.txt"; die "the second run failed"; }
  cat "$outer/run1.txt"
  cmp -s "$outer/run1.txt" "$outer/run2.txt" || { diff "$outer/run1.txt" "$outer/run2.txt" || true; die "two runs gave different output (not deterministic)"; }
  cat "$outer/anchor1.txt"
  cmp -s "$outer/anchor1.txt" "$outer/anchor2.txt" || { diff "$outer/anchor1.txt" "$outer/anchor2.txt" || true; die "two runs gave different anchor results (not deterministic)"; }
  anchor_verdicts "$outer/anchor1.txt" || die "step 5b did not check every network"
  cat "$outer/freeze1.txt"
  cmp -s "$outer/freeze1.txt" "$outer/freeze2.txt" || { diff "$outer/freeze1.txt" "$outer/freeze2.txt" || true; die "two runs gave different freeze verdicts (not deterministic)"; }
  freeze_verdicts "$outer/freeze1.txt" || die "step 5c did not judge every network"
  echo "== 6. determinism: two runs, byte-identical output (sha256 $(sha256sum < "$outer/run1.txt" | cut -d' ' -f1))"
  last_line
  exit 0
fi

# ---- the inner build ---------------------------------------------------------------------------------------------------------
cd "$root"
scratch="$(mktemp -d)"
trap 'rm -rf "$scratch"' EXIT
sha() { sha256sum "$1" | cut -d' ' -f1; }
quiet() { # quiet <label> <cmd...>: run, keep the log, print it only on failure (so the output is deterministic)
  local label="$1"; shift
  "$@" > "$scratch/log.txt" 2>&1 || { cat "$scratch/log.txt" >&2; die "$label"; }
}

echo "== 1. toolchain/check.sh"
if [ "$no_tc" = 1 ]; then
  echo "   skipped (--no-toolchain-check)"
else
  quiet "toolchain/check.sh does not match toolchain/pins.env" bash toolchain/check.sh
  echo "   ok"
fi

echo "== 2. inputs: rebuild into a scratch directory or verify, then sha256sum -c"
# k table and city permutation: copy the crate (never write in the tree: the generators write into the crate root).
# The generator includes the roster by a relative path (`../../../../Resources/`), so the scratch copy keeps the tree's layout.
p1="$scratch/tree/reference/phase1-math"
mkdir -p "$p1" "$scratch/tree/Resources"
cp -r reference/phase1-math/Cargo.toml reference/phase1-math/Cargo.lock reference/phase1-math/src "$p1/"
cp Resources/city-zone-roster.csv "$scratch/tree/Resources/"
for pair in "gen_k_table:k_table.bin" "gen_city_permutation:city_permutation.bin"; do
  gen="${pair%%:*}"; out="${pair##*:}"
  quiet "$gen did not build or run" env CARGO_TARGET_DIR="$scratch/p1-target" cargo run --locked --release --manifest-path "$p1/Cargo.toml" --bin "$gen"
  cmp -s "$p1/$out" "reference/phase1-math/$out" || die "$out rebuilt by $gen differs from the committed file"
  (cd reference/phase1-math && sha256sum -c "$out.sha256" > /dev/null) || die "$out does not match its .sha256"
  echo "   $out: rebuilt by $gen into scratch, identical to the committed file, sha256 $(sha "reference/phase1-math/$out")"
done
quiet "Resources/verify.sh (the roster)" bash Resources/verify.sh
echo "   city-zone-roster.csv: Resources/verify.sh ok, sha256 $(sha Resources/city-zone-roster.csv)"
(cd Resources && quiet "build_placeholder_city_keys.py --verify" python3 build_placeholder_city_keys.py --verify)
(cd Resources && sha256sum -c city-signing-keys.bin.sha256 > /dev/null) || die "city-signing-keys.bin does not match its .sha256"
echo "   city-signing-keys.bin: PLACEHOLDER (no secret keys held), verified, sha256 $(sha Resources/city-signing-keys.bin)"
# Story 6.7a (D-921 (c)): TestNet's own table file, a byte copy of MainNet's placeholder until Story 6.7 replaces it: its pin, its length and the rule that no
# table made from a throwaway seed (Resources/throwaway-city-tables.sha256) is a genesis input.
(cd Resources && sha256sum -c city-signing-keys-testnet.bin.sha256 > /dev/null) || die "city-signing-keys-testnet.bin does not match its .sha256"
[ "$(wc -c < Resources/city-signing-keys-testnet.bin)" = 1818496 ] || die "city-signing-keys-testnet.bin is not 28,414 rows of 64 bytes (1,818,496 bytes)"
throwaway_step Resources || die "a city key table is made from a throwaway seed (Resources/throwaway-city-tables.sha256), or that list cannot be checked: never a genesis input"
if cmp -s Resources/city-signing-keys.bin Resources/city-signing-keys-testnet.bin; then
  echo "   city-signing-keys-testnet.bin: PLACEHOLDER (no secret keys held; a byte copy of the MainNet table until Story 6.7), verified, sha256 $(sha Resources/city-signing-keys-testnet.bin)"
else
  echo "   city-signing-keys-testnet.bin: TestNet's own table, not a byte copy of MainNet's (step 5c, the freeze gate, says whether it is a placeholder), verified, sha256 $(sha Resources/city-signing-keys-testnet.bin)"
fi
(cd Resources && quiet "build_localnet_city_keys.py --verify" python3 build_localnet_city_keys.py --verify)
(cd Resources && sha256sum -c city-signing-keys-localnet.bin.sha256 > /dev/null) || die "city-signing-keys-localnet.bin does not match its .sha256"
echo "   city-signing-keys-localnet.bin: LocalNet only, verified, sha256 $(sha Resources/city-signing-keys-localnet.bin)"
(cd circuits/plonk/vk && sha256sum -c agc_payment.vk.sha256 > /dev/null) || die "circuits/plonk/vk/agc_payment.vk does not match its .sha256"
vk_sha="$(sha circuits/plonk/vk/agc_payment.vk)"
grep -q "^PLONK_VK_SHA256=$vk_sha\$" toolchain/pins.env || die "circuits/plonk/vk/agc_payment.vk is not the key toolchain/pins.env pins"
# Story 14.8a: the SECOND compiled-in key, the two-input payment circuit's, checked against its .sha256 and PLONK2_VK_SHA256 the same way.
(cd circuits/plonk/vk && sha256sum -c agc_payment2.vk.sha256 > /dev/null) || die "circuits/plonk/vk/agc_payment2.vk does not match its .sha256"
vk2_sha="$(sha circuits/plonk/vk/agc_payment2.vk)"
grep -q "^PLONK2_VK_SHA256=$vk2_sha\$" toolchain/pins.env || die "circuits/plonk/vk/agc_payment2.vk is not the key toolchain/pins.env pins (PLONK2_VK_SHA256)"
if [ "$no_vk" = 1 ]; then
  echo "   agc_payment.vk: NOT REBUILT (--no-vk), sha256 matches its committed .sha256 and the pin: $vk_sha"
  echo "   agc_payment2.vk: NOT REBUILT (--no-vk), sha256 matches its committed .sha256 and the pin: $vk2_sha"
else
  quiet "circuits/plonk/check.sh (rebuilds both keys from the pinned setup)" bash circuits/plonk/check.sh
  echo "   agc_payment.vk: rebuilt by circuits/plonk/check.sh, identical to the pin, sha256 $vk_sha"
  echo "   agc_payment2.vk: rebuilt by circuits/plonk/check.sh, identical to the pin, sha256 $vk2_sha"
fi

echo "== 3. the manifests, rendered into a scratch directory and compared"
render="$scratch/render"
mkdir -p "$render"
quiet "rendering the manifests" bash -c "cd node && AGC_GENESIS_WRITE='$render' cargo test --locked --release -p tari_core --lib -- --test-threads=1 the_committed_inputs_files_are_the_rendering the_derived_manifest_is_the_genesis_hashes_as_the_code_makes_them"
(cd "$render" && sha256sum MANIFEST.mainnet.inputs MANIFEST.testnet.inputs MANIFEST.localnet.inputs MANIFEST.derived > MANIFEST.sha256)
for f in MANIFEST.mainnet.inputs MANIFEST.testnet.inputs MANIFEST.localnet.inputs MANIFEST.derived MANIFEST.sha256; do
  cmp -s "$render/$f" "genesis/$f" || die "genesis/$f is not what the code renders. It is generated, never hand-edited: run genesis/render.sh, then re-pin the genesis hashes"
  echo "   genesis/$f: equals the rendering"
done
(cd genesis && sha256sum -c MANIFEST.sha256 > /dev/null) || die "sha256sum -c genesis/MANIFEST.sha256"

# Story 17.23: the append-only launch registry is a genesis input file; its agreement with the compiled nonces is the `launch_nonce_*` tests'.
[ -s genesis/LAUNCHES ] || die "genesis/LAUNCHES is missing or empty (Story 17.23: the append-only registry of launch nonces)"
echo "   genesis/LAUNCHES: present"

echo "== 4. drift tests"
quiet "the Rust genesis tests (manifest, digest carried, any input changes G, derived file, section 2, economy.md)" \
  bash -c "cd node && cargo test --locked --release -p tari_core --lib -- --test-threads=1 blocks::genesis_manifest blocks::genesis_block blocks::agc_block::genesis_manifest_tests launch_nonce"
quiet "the aux-chain pins, the KATs and the reachability scan" \
  bash -c "cd node && cargo test --locked --release -p tari_core --lib -- --test-threads=1 aux_chain agc_block_known_answer reachable_from_no_live_path reachability_allowlists agc_block_genesis_is_the_empty_tree"
quiet "tests/genesis_allocates_nothing.rs" bash -c "cd node && cargo test --locked --release -p tari_core --test genesis_allocates_nothing"
quiet "kat_independent.py --check" python3 node/base_layer/core/src/blocks/agc_block/kat_independent.py --check
echo "   ok"

echo "== 5. the digest each genesis carries (sha256 of its inputs file), and its G"
for n in mainnet testnet localnet; do
  echo "   $n inputs digest $(sha "genesis/MANIFEST.$n.inputs")  G $(sed -n "s/^$n\.genesis_id = //p" genesis/MANIFEST.derived)"
done
echo "   DRAFT [CANDIDATE]: not a published genesis; the city keys are PLACEHOLDER on mainnet and testnet (Story 7.4b must see it)"

# Step 5b writes to the anchor log, not to stdout (see the header).
anchor_log="${AGC_GENESIS_ANCHOR_LOG:-/dev/stderr}"
echo "== 5b. the anchor check: each genesis timestamp against its not-before text (limit $ANCHOR_MAX_SKEW_SECS s)" >> "$anchor_log"
quiet "extracting the not-before text and the timestamp from the built geneses" \
  bash -c "cd node && AGC_GENESIS_ANCHOR_WRITE='$scratch/anchor' cargo test --locked --release -p tari_core --lib -- --test-threads=1 genesis_anchor_inputs_are_extracted_from_the_built_genesis"
anchor_step "$scratch/anchor" >> "$anchor_log" || exit 1

# Step 5c writes to the freeze log, not to stdout (see the header). A VERDICT per network, never a failure for a placeholder: `--freeze <network>` refuses.
freeze_log="${AGC_GENESIS_FREEZE_LOG:-/dev/stderr}"
echo "== 5c. the freeze gate: each network's Foundation signer, founder key and city key table against the known placeholders (a verdict; --freeze <network> refuses)" >> "$freeze_log"
quiet "extracting the authority keys and the city key table from the compiled constants" \
  bash -c "cd node && AGC_GENESIS_FREEZE_WRITE='$scratch/freeze' cargo test --locked --release -p tari_core --lib -- --test-threads=1 story_1_28_the_extraction_writes_one_file_per_network"
freeze_step "$scratch/freeze" none >> "$freeze_log" || exit 1
