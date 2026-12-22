#!/usr/bin/env bash
# Story 16.33 (D-823): the step `git bisect run` takes for ONE ten-node leg. Builds the commit under test, brings up a fresh network, runs the one leg, brings it down.
#
#   bisect_leg.sh [--repo DIR] [--timeout SECONDS] [--build-only] LEG [UP_FLAGS...]
#
# Exit codes (git bisect's): 0 the leg passed (good); 1 the leg failed (bad); 125 SKIP (the commit does not build, its network does not start, or the leg does not exist
# there: the DW-969 bisect met two commits that did not compile); 129 ABORT the whole bisect (a automated development run started, or more than BISECT_SKIP_CAP skips in a row:
# "not bisectable"). `down.sh` always runs (a trap), pass or fail.
#
# The tier copies this script OUT of the tree before it bisects (an old commit may not have it) and runs the copy with --repo pointing at the tier's worktree.
# Environment: BISECT_GUARD (a command; non-zero = stop: the loop guard), BISECT_SKIP_FILE and BISECT_SKIP_CAP (consecutive-skip counter, cap),
# and, for the unit test only, BISECT_BUILD_CMD / BISECT_UP_CMD / BISECT_LEG_CMD / BISECT_DOWN_CMD (a stub for each step; they receive the leg and flags as arguments).
set -uo pipefail
HERE="$(cd "$(dirname "${BASH_SOURCE[0]}")" && pwd)"
REPO="" TIMEOUT=1800 BUILD_ONLY=0
while [ $# -gt 0 ]; do
  case "$1" in
    --repo) REPO="$2"; shift 2 ;;
    --timeout) TIMEOUT="$2"; shift 2 ;;
    --build-only) BUILD_ONLY=1; shift ;;
    *) break ;;
  esac
done
[ -n "$REPO" ] || REPO="$(cd "$HERE/../.." && pwd)"
LEG="${1:-}"; [ "$BUILD_ONLY" = 1 ] || [ -n "$LEG" ] || { echo "usage: bisect_leg.sh [--repo DIR] [--timeout S] [--build-only] LEG [UP_FLAGS...]" >&2; exit 2; }
[ $# -eq 0 ] || shift
UP_FLAGS=("$@")

real_build() {
  ( source "$REPO/testnet/scripts/lib.sh" && cd "$REPO/node" && env $(cargo_env) cargo build --release --locked ${AGC_CARGO_FLAGS:-} --features localnet-foundation-signer -p agc_node --bins --examples )
}
build()  { if [ -n "${BISECT_BUILD_CMD:-}" ]; then $BISECT_BUILD_CMD; else real_build; fi; }
up()     { if [ -n "${BISECT_UP_CMD:-}" ]; then $BISECT_UP_CMD "$LEG" "${UP_FLAGS[@]}"; else "$REPO/testnet/scripts/up.sh" --nodes 10 --monero regtest "${UP_FLAGS[@]}"; fi; }
leg()    { if [ -n "${BISECT_LEG_CMD:-}" ]; then $BISECT_LEG_CMD "$LEG"; else timeout "$TIMEOUT" "$REPO/testnet/scripts/agc_live.sh" "$LEG"; fi; }
down()   { if [ -n "${BISECT_DOWN_CMD:-}" ]; then $BISECT_DOWN_CMD; else "$REPO/testnet/scripts/down.sh" --quiet; fi; }

skip() {                       # 125, counting consecutive skips; past the cap the bisect is "not bisectable" and is aborted (129)
  local n=0
  if [ -n "${BISECT_SKIP_FILE:-}" ]; then n=$(( $(cat "$BISECT_SKIP_FILE" 2>/dev/null || echo 0) + 1 )); echo "$n" > "$BISECT_SKIP_FILE"; fi
  if [ -n "${BISECT_SKIP_CAP:-}" ] && [ "$n" -gt "$BISECT_SKIP_CAP" ]; then echo "not bisectable: $n skipped commits in a row (cap $BISECT_SKIP_CAP)" >&2; exit 129; fi
  echo "skip ($1)" >&2; exit 125
}
reset_skips() { [ -z "${BISECT_SKIP_FILE:-}" ] || echo 0 > "$BISECT_SKIP_FILE"; }

if [ -n "${BISECT_GUARD:-}" ] && ! $BISECT_GUARD >/dev/null 2>&1; then echo "stopping: a automated development run is live" >&2; exit 129; fi
trap 'down >/dev/null 2>&1 || true' EXIT
build || { [ "$BUILD_ONLY" = 1 ] && exit 1; skip "does not build"; }
[ "$BUILD_ONLY" = 1 ] && exit 0
up || skip "its network does not start"
leg; rc=$?
case "$rc" in
  0) reset_skips; exit 0 ;;
  1|124) reset_skips; exit 1 ;;      # 124: the leg timed out, which is a failure of the leg (bad), not a commit that cannot be judged
  *) skip "the leg ended $rc (usage error or a missing leg)" ;;
esac
