#!/usr/bin/env bash
# Story 19.20: the fixture test of pool_share_report.sh. Run: bash testnet/scripts/pool_share_report_test.sh
set -euo pipefail
here="$(cd "$(dirname "$0")" && pwd)"
R="$here/pool_share_report.sh"
T="$(mktemp -d)"; trap 'rm -rf "$T"' EXIT
fail() { echo "FAIL: $*" >&2; exit 1; }
sq() { tr -s ' ' <<<"$1"; }
has() { grep -qF -- "$(sq "$2")" <<<"$(sq "$1")" || fail "missing: $2
$1"; }
hasnt() { ! grep -qF -- "$(sq "$2")" <<<"$(sq "$1")" || fail "should not contain: $2
$1"; }

# window 0 (blocks 0-9, --window 10): A 3 (30 %), B 2 (20 %), C 1, 4 unattributed; A is a founder, B is P2Pool
# window 1 (blocks 10-19): A 2 (20 %), B 2 (20 %), 6 unattributed; window 2 (20-24): only 5 blocks
{
echo "height,entity,group"
for h in 0 1 2; do echo "$h,A,founder"; done
for h in 3 4; do echo "$h,B,p2pool"; done
echo "5,C,"
for h in 6 7 8 9; do echo "$h,,"; done
for h in 10 11; do echo "$h,A,founder"; done
for h in 12 13; do echo "$h,B,p2pool"; done
for h in 14 15 16 17 18 19; do echo "$h,-,"; done
for h in 20 21 22 23 24; do echo "$h,A,founder"; done
} > "$T/f.csv"
out="$(rc=0; "$R" --window 10 "$T/f.csv" || rc=$?; [ "$rc" = 3 ] || echo "BAD EXIT $rc" >&2; true)"; "$R" --window 10 "$T/f.csv" >/dev/null && fail "a ladder trigger must exit non-zero" || [ "$?" = 3 ] || fail "ladder trigger exit status must be 3"
has "$out" "window 0 (blocks 0-9)"
has "$out" "A                             3 blocks  30.00%  LADDER TRIGGER (over 27%)"
hasnt "$out" "FLAG"
has "$out" "B                             2 blocks  20.00%"
has "$out" "(unattributed)                4 blocks  40.00%"
has "$out" "P2Pool aggregate               2 blocks  20.00%"
has "$out" "founders+supporters            3 blocks  30.00%"
has "$out" "window 1 (blocks 10-19)"
has "$out" "(unattributed)                6 blocks  60.00%"
has "$out" "window 2 (blocks 20-29): INCOMPLETE, 5 of 10 blocks; not judged"
# only window 1 and 0 are judged: the incomplete window prints no entity line for A at 100 %
hasnt "$out" "100.00%"

# a share over 25 % and not over 27 % is only a flag, and the thresholds are parameters
out="$("$R" --window 10 --trigger-pct 35 "$T/f.csv")"  # no trigger: exit 0
has "$out" "A                             3 blocks  30.00%  FLAG (over 25%)"
out="$("$R" --window 10 --flag-pct 10 --trigger-pct 25 "$T/f.csv" || true)"
has "$out" "A                             3 blocks  30.00%  LADDER TRIGGER (over 25%)"
has "$out" "B                             2 blocks  20.00%  FLAG (over 10%)"

# the 3,600-block default, from stdin, aligned to multiples of 3,600: 3,600 blocks, X owns 1,000 (27.78 %), the rest Y
awk 'BEGIN { for (h = 3600; h < 7200; h++) printf "%d,%s,\n", h, (h < 4600 ? "X" : "Y") }' | "$R" > "$T/o.txt" || [ "$?" = 3 ] || fail "default window run"
out="$(cat "$T/o.txt")"
has "$out" "window 1 (blocks 3600-7199)"
has "$out" "X                          1000 blocks  27.78%  LADDER TRIGGER (over 27%)"
has "$out" "Y                          2600 blocks  72.22%  LADDER TRIGGER (over 27%)"

# negative controls: a repeated height and a non-numeric height are refused
printf '1,A,\n1,B,\n' > "$T/dup.csv"
! "$R" --window 10 "$T/dup.csv" >/dev/null 2>"$T/err" || fail "a repeated height must be refused"
has "$(cat "$T/err")" "appears twice"
printf '1,A,\nx,B,\n' > "$T/nan.csv"
! "$R" --window 10 "$T/nan.csv" >/dev/null 2>"$T/err" || fail "a non-numeric height must be refused"
# the exact boundaries, window 100: exactly 25.00 % is no flag, 26 % is a flag, exactly 27.00 % is a flag and no trigger, 28 % is a trigger
bound() { awk -v n="$1" 'BEGIN { for (h = 0; h < 100; h++) printf "%d,%s,\n", h, (h < n ? "A" : "-") }' > "$T/b.csv"; rc=0; out="$("$R" --window 100 "$T/b.csv")" || rc=$?; }
bound 25; [ "$rc" = 0 ] || fail "25.00% exit $rc"; has "$out" "A 25 blocks 25.00%"; hasnt "$out" "FLAG"; hasnt "$out" "TRIGGER"
bound 26; [ "$rc" = 0 ] || fail "26% exit $rc"; has "$out" "A 26 blocks 26.00% FLAG (over 25%)"; hasnt "$out" "TRIGGER"
bound 27; [ "$rc" = 0 ] || fail "27.00% exit $rc"; has "$out" "27.00% FLAG (over 25%)"; hasnt "$out" "TRIGGER"
bound 28; [ "$rc" = 3 ] || fail "28% exit $rc"; has "$out" "28.00% LADDER TRIGGER (over 27%)"

# --help prints only the usage, exits 0; a bad --window, a missing value and an unknown option exit 2 with a message
out="$("$R" --help)"; has "$out" "usage: pool_share_report.sh"; hasnt "$out" "Story 19.20"; hasnt "$out" "set -euo"
for bad in "--window 0" "--window -5" "--window abc" "--window 3.5" "--window" "--bogus" "--flag-pct x" "--trigger-pct"; do
  rc=0; "$R" $bad "$T/f.csv" >/dev/null 2>"$T/err" || rc=$?
  [ "$rc" = 2 ] || fail "'$bad' must exit 2, got $rc"
  [ -s "$T/err" ] || fail "'$bad' must say why"
done
rc=0; "$R" "$T/nonexistent.csv" >/dev/null 2>&1 || rc=$?; [ "$rc" = 2 ] || fail "an unreadable file exits 2, got $rc"
# a blank line is skipped; no complete window (or no blocks) is not "no trigger": exit 4
printf 'height,entity,group\n0,A,\n\n1,A,\n' > "$T/short.csv"
rc=0; "$R" --window 10 "$T/short.csv" >/dev/null || rc=$?; [ "$rc" = 4 ] || fail "no complete window must exit 4, got $rc"
rc=0; printf '' | "$R" --window 10 - >/dev/null || rc=$?; [ "$rc" = 4 ] || fail "no blocks must exit 4, got $rc"
echo "pool_share_report_test: all checks passed"
