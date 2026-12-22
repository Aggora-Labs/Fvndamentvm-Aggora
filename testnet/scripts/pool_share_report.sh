#!/usr/bin/env bash
# Story 19.20 (D-834), closing the gap docs/security/incentives.md:23 and docs/security/launch-security.md (Part D, Story 4.6) name: the pool-share report.
# [CANDIDATE]. An OPERATIONAL assertion, never a consensus rule (launch-security.md section B.3, B.4).
#
# Reads a CSV `height,entity[,group]` (one line per block; a header line is skipped; an empty entity, `-` or `unattributed` is the
# unattributed share; group is `p2pool`, `founder` or `supporter`, or empty) from a file or stdin, and prints for each NON-OVERLAPPING window
# of 3,600 blocks aligned to multiples of 3,600 (the first report is at block 3,600): every attributable entity's share, a flag over 25 %,
# a LADDER TRIGGER mark over 27 %, the unattributed share, P2Pool's aggregate, and the founders-plus-supporters figure, the last two separately.
# A window that does not hold all its blocks is listed INCOMPLETE and is not judged. Reading a node's blocks into this CSV is the operator's
# step (the coinbase tag to entity map is Story 4.6's).
#
#   pool_share_report.sh [--window N] [--flag-pct 25] [--trigger-pct 27] [FILE|-]
# Exit status: 0 no ladder trigger; 3 a LADDER TRIGGER fired; 2 bad usage or input.
set -euo pipefail
usage() {
  cat <<'USAGE'
usage: pool_share_report.sh [--window N] [--flag-pct P] [--trigger-pct P] [FILE|-]
  Reads a CSV `height,entity[,group]` (group: p2pool, founder, supporter or empty) from FILE or stdin.
  Prints each attributable entity's share per non-overlapping window of N blocks (default 3600) aligned to multiples of N,
  a FLAG over 25 % (--flag-pct), a LADDER TRIGGER over 27 % (--trigger-pct), the unattributed share, P2Pool's aggregate
  and the founders-plus-supporters figure. Exit 0: no trigger; 3: a ladder trigger fired; 2: bad usage or input.
USAGE
}
die() { echo "pool_share_report.sh: $1" >&2; usage >&2; exit 2; }
is_pos_int() { [[ "$1" =~ ^[1-9][0-9]*$ ]]; }
is_pct() { [[ "$1" =~ ^[0-9]+(\.[0-9]+)?$ ]]; }
W=3600 FLAG=25 TRIG=27 FILE=- GOT_FILE=0
while [ $# -gt 0 ]; do
  case "$1" in
    -h|--help) usage; exit 0 ;;
    --window|--flag-pct|--trigger-pct)
      [ $# -ge 2 ] || die "$1 needs a value"
      case "$1" in
        --window) is_pos_int "$2" || die "--window must be a positive integer: $2"; W="$2" ;;
        --flag-pct) is_pct "$2" || die "--flag-pct must be a number: $2"; FLAG="$2" ;;
        --trigger-pct) is_pct "$2" || die "--trigger-pct must be a number: $2"; TRIG="$2" ;;
      esac
      shift 2 ;;
    -) [ "$GOT_FILE" = 0 ] || die "more than one input"; GOT_FILE=1; FILE=-; shift ;;
    -*) die "unknown option: $1" ;;
    *) [ "$GOT_FILE" = 0 ] || die "more than one input"; GOT_FILE=1; FILE="$1"; shift ;;
  esac
done
[ "$FILE" = "-" ] || [ -r "$FILE" ] || die "cannot read $FILE"
awk -F, -v W="$W" -v FLAG="$FLAG" -v TRIG="$TRIG" '
function trim(s) { gsub(/^[ \t\r]+|[ \t\r]+$/, "", s); return s }
NR == 1 && tolower(trim($1)) == "height" { next }
trim($0) == "" { next }
{
  h = trim($1); e = trim($2); g = trim($3)
  if (h !~ /^[0-9]+$/) { printf "line %d: height is not a number: %s\n", NR, h > "/dev/stderr"; bad = 1; exit 2 }
  if (h in seen) { printf "line %d: height %s appears twice\n", NR, h > "/dev/stderr"; bad = 1; exit 2 }
  seen[h] = 1
  k = int(h / W)
  n[k]++
  if (e == "" || e == "-" || e == "unattributed") { un[k]++ } else { c[k, e]++; ents[k] = ents[k] "\n" e }
  if (g == "p2pool") p2[k]++
  if (g == "founder" || g == "supporter") fs[k]++
  if (!(k in win)) { win[k] = 1; order[++wn] = k }
}
END {
  if (bad) exit 2
  # windows in ascending order
  for (i = 1; i <= wn; i++) for (j = i + 1; j <= wn; j++) if (order[j] < order[i]) { t = order[i]; order[i] = order[j]; order[j] = t }
  for (i = 1; i <= wn; i++) {
    k = order[i]; lo = k * W; hi = lo + W - 1
    if (n[k] != W) { printf "window %d (blocks %d-%d): INCOMPLETE, %d of %d blocks; not judged\n", k, lo, hi, n[k], W; continue }
    printf "window %d (blocks %d-%d)\n", k, lo, hi; judged = 1
    split(ents[k], list, "\n"); delete done; m = 0
    for (x in list) { e = list[x]; if (e == "" || (e in done)) continue; done[e] = 1; names[++m] = e }
    for (a = 1; a <= m; a++) for (b = a + 1; b <= m; b++) if (c[k, names[b]] > c[k, names[a]] || (c[k, names[b]] == c[k, names[a]] && names[b] < names[a])) { t = names[a]; names[a] = names[b]; names[b] = t }
    for (a = 1; a <= m; a++) {
      p = 100 * c[k, names[a]] / W
      mark = ""
      if (p > TRIG) { mark = "  LADDER TRIGGER (over " TRIG "%)"; trig = 1 } else if (p > FLAG) mark = "  FLAG (over " FLAG "%)"
      printf "  %-24s %6d blocks %6.2f%%%s\n", names[a], c[k, names[a]], p, mark
    }
    printf "  %-24s %6d blocks %6.2f%%\n", "(unattributed)", un[k] + 0, 100 * (un[k] + 0) / W
    printf "  %-24s %6d blocks %6.2f%%\n", "P2Pool aggregate", p2[k] + 0, 100 * (p2[k] + 0) / W
    printf "  %-24s %6d blocks %6.2f%%\n", "founders+supporters", fs[k] + 0, 100 * (fs[k] + 0) / W
  }
  if (wn == 0) { print "no blocks read"; exit 4 }
  if (trig) exit 3
  if (!judged) { print "no complete window: nothing judged"; exit 4 }
}' "$FILE"
