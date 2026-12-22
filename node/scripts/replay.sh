#!/usr/bin/env bash
# Story 2.8a (D-79): replay a plan.bin through the node and compare it with the model. MEASURES NOTHING.
#
#   replay.sh plan.bin [--compare testnet/sim] [--state-out FILE] [--inject-node-skew HEIGHT]
#
# plan.bin comes from the simulator:  agc-testnet-sim --wallets N --epochs E --roster Resources/city-zone-roster.csv --out plan.bin
# (the node's roster, so city numbers mean the same thing on both sides).
#
# Exit: 0 agreed | 1 DIVERGENCE (the model wins: a disagreement is a node defect) | 2 plan REFUSED (named reason, nothing
# replayed) | 3 HARNESS error (a build or the simulator itself failed: says nothing about the node) | 64 usage.
# Deterministic: the same plan gives the same `state_sha256` on any machine.
set -euo pipefail

usage() {
  cat >&2 <<'USAGE'
usage: replay.sh plan.bin [--compare testnet/sim] [--state-out FILE] [--inject-node-skew HEIGHT]
  plan.bin             a replay plan written by the simulator (--out / --plan)
  --compare DIR        also run the simulator in DIR on the plan's parameters, refuse the plan unless the simulator
                       makes it byte for byte, and demand every city counter match to the unit.
                       reference/phase1-math (through the simulator) is treated as correct.
  --state-out FILE     write the final state (28,414 x u128 big-endian); byte-identical across runs and machines
  --inject-node-skew H harness self-test only: corrupt the NODE's counter at height H to prove the detector fires
exit: 0 agreed | 1 divergence (first height named) | 2 plan refused | 3 harness error | 64 usage
USAGE
  exit 64
}

[ "$#" -ge 1 ] || usage
case "$1" in -h|--help|-*) usage ;; esac

HERE="$(cd "$(dirname "${BASH_SOURCE[0]}")" && pwd)"
NODE="$(cd "$HERE/.." && pwd)"
ROOT="$(cd "$NODE/.." && pwd)"

PLAN="$1"; shift
COMPARE=""; STATE_OUT=""; SKEW=""
while [ "$#" -gt 0 ]; do
  case "$1" in
    --compare)          [ "$#" -ge 2 ] || usage; COMPARE="$2"; shift 2 ;;
    --state-out)        [ "$#" -ge 2 ] || usage; STATE_OUT="$2"; shift 2 ;;
    --inject-node-skew) [ "$#" -ge 2 ] || usage; SKEW="$2"; shift 2 ;;
    *) usage ;;
  esac
done
[ -f "$PLAN" ] || { echo "REFUSED: no such plan file: $PLAN" >&2; exit 2; }

# The build recipe for this machine (memory: node-build-environment): sqlite's -dev symlink lives in miniconda.
if [ -z "${LIBRARY_PATH:-}" ] && [ -d "$HOME/miniconda3/lib" ]; then export LIBRARY_PATH="$HOME/miniconda3/lib"; fi
BIN="$NODE/target/release/examples/agc_replay"
echo "building the replay driver (node/base_layer/core/examples/agc_replay.rs)..." >&2
(cd "$NODE" && cargo build --release -q -p tari_core --example agc_replay) >&2 \
  || { echo "HARNESS ERROR: the replay driver did not build; nothing was replayed" >&2; exit 3; }

driver_args=("$PLAN")
[ -z "$STATE_OUT" ] || driver_args+=(--state-out "$STATE_OUT")
[ -z "$SKEW" ] || driver_args+=(--inject-node-skew "$SKEW")

TMP=""
cleanup() { [ -z "$TMP" ] || rm -rf "$TMP"; }
trap cleanup EXIT

if [ -n "$COMPARE" ]; then
  [ -d "$COMPARE" ] || { echo "REFUSED: --compare directory not found: $COMPARE" >&2; exit 2; }
  COMPARE="$(cd "$COMPARE" && pwd)"
  # Validate the plan first: a bad plan is refused here, before the simulator runs.
  hdr="$("$BIN" "$PLAN" --header)" || exit $?
  wallets="${hdr#wallets=}"; wallets="${wallets%% *}"
  epochs="${hdr##*epochs=}"
  echo "building the simulator in $COMPARE..." >&2
  (cd "$COMPARE" && cargo build --release -q) >&2 \
    || { echo "HARNESS ERROR: the simulator in $COMPARE did not build" >&2; exit 3; }
  TMP="$(mktemp -d)"
  echo "simulator: $wallets wallets, $epochs epochs (the model: reference/phase1-math)" >&2
  "$COMPARE/target/release/agc-testnet-sim" "$wallets" "$epochs" 1 \
      --roster "$ROOT/Resources/city-zone-roster.csv" --dump "$TMP/sim.csv" --out "$TMP/sim.plan" >"$TMP/sim.log" 2>&1 \
    || { echo "HARNESS ERROR: the simulator's own run failed (not a node result):" >&2; tail -5 "$TMP/sim.log" >&2; exit 3; }
  # The node is fed THIS plan and judged against THIS simulator: unless the simulator makes the very same plan, a
  # mismatch would be a different seed, roster or rule set, and blaming the node for it would be a false divergence.
  cmp -s "$PLAN" "$TMP/sim.plan" || {
    echo "REFUSED: $PLAN is not the plan the simulator in $COMPARE makes for $wallets wallets and $epochs epochs" >&2
    echo "         (a different seed, roster or simulator version); re-make it with that simulator's --out" >&2
    exit 2
  }
  driver_args+=(--expect-csv "$TMP/sim.csv")
fi

rc=0
"$BIN" "${driver_args[@]}" || rc=$?
exit "$rc"
