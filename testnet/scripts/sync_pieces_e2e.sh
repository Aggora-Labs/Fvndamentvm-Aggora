#!/usr/bin/env bash
# Story 16.25 (D-815 §3, DW-553): a block above ONE message crosses ten agc_node processes through `t/agcsync/2` (the second sync protocol: a block as a START and
# pieces). TWO legs, either on a network at any height: `--sp-leg pieces` (the default: a stopped node is restarted behind a block carrying a real payment, which is more than
# one message on this build, and reaches the tip through the pieces) and `--sp-leg v1-only` (every other node is restarted with AGC_LOCALNET_NO_PIECES_SERVICE=1, so the peer
# offers no version 2: the node syncs every block that FITS and reports the one that does not as unservable, with no ban).
# AGREEMENT is the claim; loopback proves agreement, not propagation, and no real 6 MiB block crosses (none exists before a median of about 2.8 MiB, Story 16.16).
# Needs the network from `testnet/scripts/up.sh --build` with agc_node, agc_miner and the agc_pay example built WITH `localnet-small-sync-message` (and localnet-foundation-signer):
#   (cd node && cargo build --release -p agc_node --bins --examples --features localnet-small-sync-message,localnet-foundation-signer)
# ⛔ Story 4.8 (D-826 §1 (i)): the feature ALONE no longer lowers anything; every node must be started with the variables too (up.sh carries them into start.sh):
#   AGC_LOCALNET_ONE_MESSAGE_LIMIT=1100 AGC_LOCALNET_PIECE_BYTES=512 testnet/scripts/up.sh ...
# ~5 GB RAM: stop it (down.sh) before a loop run. Check the binary: `grep -qa AGC-LOCALNET-SMALL-SYNC-MESSAGE node/target/release/agc_node`. Options: `agc_live.py sync-pieces --help`.
set -euo pipefail
source "$(dirname "${BASH_SOURCE[0]}")/lib.sh"
grep -qa "$SMALL_SYNC_MARKER" "$AGC_NODE" || die "$AGC_NODE was built WITHOUT the localnet-small-sync-message feature: no block would be above one message. Build it with --features localnet-small-sync-message"
grep -qs '^export AGC_LOCALNET_ONE_MESSAGE_LIMIT=' "$RUN/node0/start.sh" || die "the running network's nodes were started without AGC_LOCALNET_ONE_MESSAGE_LIMIT (Story 4.8: the feature alone is inert): restart it with AGC_LOCALNET_ONE_MESSAGE_LIMIT=1100 AGC_LOCALNET_PIECE_BYTES=512 testnet/scripts/up.sh ..."
inhibit_sleep "$@"
exec python3 "$(dirname "${BASH_SOURCE[0]}")/agc_live.py" sync-pieces "$@"
