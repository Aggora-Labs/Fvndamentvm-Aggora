#!/usr/bin/env bash
# Story 23.7 (D-844): an award, a cancellation, a Foundation payment, a term seal, a city re-key and a founder checkpoint, each signed HYBRID with LocalNet's
# published keys, accepted by every one of ten agc_node processes, and each refused by every one with a forged Ed25519 half and with a forged SLH-DSA half
# (authority_hybrid.py, the `authority-hybrid` leg of agc_live.py). Loopback proves agreement, not propagation.
# One command: it stops any network, brings up a FRESH one (a seal and a re-key can be made once on a chain), runs the leg, copies the run's record and
# console to testnet/results/story-23-7/, and stops the network (also when the run fails). ~5 GB RAM for ten nodes.
#
#   testnet/scripts/authority_hybrid_e2e.sh --build     build the node and its tools WITH both LocalNet signers first (published, worthless keys)
#   testnet/scripts/authority_hybrid_e2e.sh             the same, on binaries already built that way (it refuses others)
#   testnet/scripts/authority_hybrid_e2e.sh --keep-up   leave the network running afterwards (you must run down.sh yourself)
set -euo pipefail
source "$(dirname "${BASH_SOURCE[0]}")/lib.sh"
inhibit_sleep "$@"
BUILD=0; KEEP=0
for a in "$@"; do
  case "$a" in
    --build) BUILD=1 ;;
    --keep-up) KEEP=1 ;;
    -h|--help) sed -n '2,10p' "$0"; exit 0 ;;
    *) die "unknown option: $a" ;;
  esac
done
if [ "$BUILD" = 1 ]; then
  say "building agc_node, agc_miner, agc_sign, agc_checkpoint and agc_pay WITH both LocalNet signer features"
  (cd "$REPO/node" && env $(cargo_env) cargo build --release --locked -p agc_node --bins --examples --features localnet-foundation-signer,localnet-checkpoint-signer)
fi
for f in "$AGC_NODE" "$AGC_MINER" "$BIN/agc_sign" "$BIN/agc_checkpoint" "$BIN/examples/agc_pay"; do
  [ -x "$f" ] || die "$f is missing: run with --build"
done
for seed in "$FOUNDATION_SEED" "$CHECKPOINT_SEED"; do
  grep -qa "$seed" "$AGC_NODE" || die "$AGC_NODE lacks a LocalNet signer ($seed): run with --build"
done

stop() { "$SCRIPTS/down.sh" --quiet || true; }
stop
[ "$KEEP" = 1 ] || trap stop EXIT
"$SCRIPTS/up.sh" --nodes 10
say "read-only view of the run: tmux attach -r -t $SESSION   (Ctrl-b d to leave)"
OUT="$REPO/testnet/results/story-23-7"
mkdir -p "$OUT"
stamp="$(date +%Y%m%dT%H%M%S)"
started="$RUN/authority_hybrid.started"
touch "$started"                     # only a record written after this line is this run's
rc=0
python3 -u "$SCRIPTS/agc_live.py" authority-hybrid 2>&1 | tee "$OUT/authority_hybrid-$stamp.log" || rc=$?
record="$(find "$RUN/results" -name 'authority_hybrid_23_7-*.json' -newer "$started" 2>/dev/null | sort | tail -1 || true)"
[ -z "$record" ] || cp "$record" "$OUT/"
if [ "$rc" = 0 ] && [ -z "$record" ]; then die "the leg passed but wrote no record in $RUN/results"; fi
if [ "$KEEP" = 1 ]; then say "the network is still UP (--keep-up): testnet/scripts/down.sh stops it"; fi
exit "$rc"
