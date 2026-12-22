#!/usr/bin/env bash
# Story 6.0: THE MVP ACCEPTANCE TEST. All four mechanisms end to end on the private network, from a clean genesis, checked against
# reference/phase1-math replayed over the same inputs. One command, no manual step: it stops any network, brings up a FRESH one, runs
# `agc_live.py mvp`, and stops the network again (also when the run fails). ~5 GB RAM for ten nodes; about 3 minutes of scenario once the network is up (about 5 with the bring-up).
#
#   testnet/scripts/mvp_end_to_end.sh                 the acceptance run: ten nodes (docs/operations/mvp-acceptance.md)
#   testnet/scripts/mvp_end_to_end.sh --quick         the development smoke run: ONE node, no partition, no year boundary (about 3 minutes with the bring-up)
#   testnet/scripts/mvp_end_to_end.sh --build         build the node, the miner and agc_pay WITH the LocalNet Foundation signer first (the
#                                                     Foundation-payment leg signs with a published, worthless key that only that build carries)
#   testnet/scripts/mvp_end_to_end.sh --keep-up       leave the network running afterwards (you must run down.sh yourself)
# Anything else goes to `agc_live.py mvp` (see `agc_live.py mvp --help`). Watch it read-only: tmux attach -r -t agc-testnet
# ⚠️ Loopback proves agreement, not propagation; difficulty 1 shows no proof of work; nothing here is audited (I-9).
source "$(dirname "${BASH_SOURCE[0]}")/lib.sh"
inhibit_sleep "$@"
NODES=10; BUILD=0; KEEP=0; ARGS=()
for a in "$@"; do
  case "$a" in
    --quick) NODES=1; ARGS+=("$a") ;;
    --build) BUILD=1 ;;
    --keep-up) KEEP=1 ;;
    -h|--help) sed -n '2,13p' "$0"; exit 0 ;;
    *) ARGS+=("$a") ;;
  esac
done
if [ "$BUILD" = 1 ]; then
  say "building agc_node, agc_miner and agc_pay (examples) WITH the localnet-foundation-signer feature, and the model replay"
  (cd "$REPO/node" && env $(cargo_env) cargo build --release --locked -p agc_node --bins --examples --features localnet-foundation-signer)
  (cd "$REPO/reference/phase1-math" && cargo build --release --locked --bin mvp_replay)
fi
PAY="$BIN/examples/agc_pay"
[ -x "$PAY" ] || die "$PAY is missing: run with --build"
grep -qa "$FOUNDATION_SEED" "$PAY" || die "$PAY was built WITHOUT the localnet-foundation-signer feature, so it cannot sign the Foundation payment: run with --build"
grep -qa "$FOUNDATION_SEED" "$AGC_NODE" || die "$AGC_NODE was built WITHOUT the localnet-foundation-signer feature: the network would refuse the Foundation payment's signer. Run with --build"

stop() { "$SCRIPTS/down.sh" --quiet || true; }
stop
[ "$KEEP" = 1 ] || trap stop EXIT
"$SCRIPTS/up.sh" --nodes "$NODES" --no-proxy
say "read-only view of the run: tmux attach -r -t $SESSION   (Ctrl-b d to leave)"
rc=0
python3 "$SCRIPTS/agc_live.py" mvp ${ARGS[@]+"${ARGS[@]}"} || rc=$?
if [ "$KEEP" = 1 ]; then say "the network is still UP (--keep-up): testnet/scripts/down.sh stops it"; fi
exit "$rc"
