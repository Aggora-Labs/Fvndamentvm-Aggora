#!/usr/bin/env bash
# Story 19.12 (D-834, F10), deliverable C: make the committed TestNet floor fixture (node/base_layer/core/tests/data/story_19_12/). [CANDIDATE]; nothing here clears I-9.
# One AGC header mined ONCE at TestNet's floor (60,000) with Story 19.11's solver, from a REAL monerod regtest template that carries several real transactions,
# with the merge-mining tag and aux proof built by P2Pool's own code (pinned by toolchain/pins.env, fetched by fetch_p2pool.sh).
#
#   testnet/scripts/make_floor_fixture.sh                 # 6 solver threads, light mode (256 MiB), one heavy build at a time. The solve is a RANDOM draw: the
#                                                         # expected 60,000 hashes are a few minutes on a quiet i7-8700, the one committed run took 1,535 s (276,577
#                                                         # hashes on a loaded machine); allow 5 to 45 minutes, plus the builds
#   AGC_FLOOR_THREADS=10 testnet/scripts/make_floor_fixture.sh
#
# What it does: (1) fetch the pinned monerod and build the P2Pool driver (testnet/tools/p2pool_mm_driver/build.sh); (2) start a regtest monerod (fixed difficulty 1,
# private ports, a scratch directory) and the wallet RPC that ships in the same pinned tarball; mine 130 blocks to the wallet and make FIVE real transfers, so the
# daemon's mempool holds five real RingCT transactions; (3) ask the daemon for a block template (it carries those five); (4) stop both; (5) run the generator
# `write_the_story_19_12_floor_fixture` (node/applications/agc_node/src/story_19_12_gen.rs: an in-process TestNet node, the P2Pool tag, the solver, the node's own accept).
# The fixture NAMES the genesis id in force when it is made: remake it when the genesis moves (the first test of the fixture says so).
# Needs: the cargo environment of node-build-environment (on server: `source ~/toolchains/autotools/env.sh`, no LIBRARY_PATH), jq, curl, g++, libssl-dev.
set -euo pipefail
source "$(dirname "${BASH_SOURCE[0]}")/lib.sh"

OUT="$(realpath -m -- "${OUT:-$REPO/node/base_layer/core/tests/data/story_19_12}")"   # absolute: the generator runs from node/
WORK="$(realpath -m -- "${WORK:-$HOME/scratch-tmp/floor-fixture}")"   # deleted and remade below: never the repository, inside it, above it, / or $HOME
REPO_REAL="$(realpath -m -- "$REPO")"; HOME_REAL="$(realpath -m -- "$HOME")"
case "$WORK" in
  / | "$HOME_REAL" | "$REPO_REAL" | "$REPO_REAL"/*) die "refusing WORK=$WORK: it is /, \$HOME, the repository or inside it" ;;
esac
case "$REPO_REAL/" in "$WORK"/*) die "refusing WORK=$WORK: it contains the repository" ;; esac
case "$HOME_REAL/" in "$WORK"/*) die "refusing WORK=$WORK: it contains \$HOME" ;; esac
case "$OUT/" in "$WORK"/*) die "refusing OUT=$OUT: it is inside WORK=$WORK, which is deleted" ;; esac
BASE="${FLOOR_BASE_PORT:-29300}"                      # monerod p2p, rpc, zmq, wallet rpc = BASE..BASE+3
MRPC=$((BASE + 1)); WRPC=$((BASE + 3))
THREADS="${AGC_FLOOR_THREADS:-6}"

MONEROD_BIN="$("$SCRIPTS/fetch_monerod.sh")"
WALLET_BIN="$(dirname "$MONEROD_BIN")/monero-wallet-rpc"
[ -x "$WALLET_BIN" ] || die "no monero-wallet-rpc beside $MONEROD_BIN"
DRIVER="$("$REPO/testnet/tools/p2pool_mm_driver/build.sh")"    # its output path is P2POOL_DRIVER_OUT, never this script's OUT
say "P2Pool driver: $DRIVER (P2Pool $P2POOL_VERSION $P2POOL_COMMIT)"

rm -rf "$WORK"; mkdir -p "$WORK/monerod" "$WORK/wallets" "$WORK/ringdb" "$OUT"
pids=()
cleanup() { for p in "${pids[@]:-}"; do [ -n "$p" ] && kill "$p" 2>/dev/null || true; done; }
trap cleanup EXIT

rpc() { curl -sf -m 120 "http://127.0.0.1:$1/json_rpc" -d "$2"; }
setsid "$MONEROD_BIN" --regtest --fixed-difficulty 1 --offline --no-igd --data-dir "$WORK/monerod" --p2p-bind-ip 127.0.0.1 --p2p-bind-port "$BASE" \
  --rpc-bind-ip 127.0.0.1 --rpc-bind-port "$MRPC" --zmq-rpc-bind-port $((BASE + 2)) --non-interactive --log-level 1 --disable-rpc-ban >"$WORK/monerod.log" 2>&1 &
pids+=("$!")
daemon_up() { rpc "$MRPC" '{"jsonrpc":"2.0","id":"0","method":"get_info"}' | jq -e '.result.height >= 1' >/dev/null; }
TIMEOUT=60 wait_for daemon_up || die "monerod did not come up (see $WORK/monerod.log)"
# --allow-mismatched-daemon-version: the wallet has no regtest mode and refuses a regtest daemon's hard fork table without it.
setsid "$WALLET_BIN" --allow-mismatched-daemon-version --daemon-address "127.0.0.1:$MRPC" --rpc-bind-ip 127.0.0.1 --rpc-bind-port "$WRPC" --disable-rpc-login \
  --wallet-dir "$WORK/wallets" --shared-ringdb-dir "$WORK/ringdb" --non-interactive --log-level 1 >"$WORK/wallet.log" 2>&1 &
pids+=("$!")
wallet_up() { rpc "$WRPC" '{"jsonrpc":"2.0","id":"0","method":"get_version"}' | jq -e '.result.version' >/dev/null; }
TIMEOUT=60 wait_for wallet_up || die "monero-wallet-rpc did not come up (see $WORK/wallet.log)"

rpc "$WRPC" '{"jsonrpc":"2.0","id":"0","method":"create_wallet","params":{"filename":"floor","password":"","language":"English"}}' | jq -e '.error == null' >/dev/null
ADDR="$(rpc "$WRPC" '{"jsonrpc":"2.0","id":"0","method":"get_address"}' | jq -r .result.address)"
say "mining 130 regtest blocks to the wallet"
rpc "$MRPC" "{\"jsonrpc\":\"2.0\",\"id\":\"0\",\"method\":\"generateblocks\",\"params\":{\"amount_of_blocks\":130,\"wallet_address\":\"$ADDR\"}}" | jq -e '.result.height >= 130' >/dev/null
sleep 8; rpc "$WRPC" '{"jsonrpc":"2.0","id":"0","method":"refresh"}' >/dev/null
for i in 1 2 3 4 5; do
  rpc "$WRPC" "{\"jsonrpc\":\"2.0\",\"id\":\"0\",\"method\":\"transfer\",\"params\":{\"destinations\":[{\"amount\":$((i * 100000000000)),\"address\":\"$ADDR\"}],\"priority\":1}}" \
    | jq -e '.result.tx_hash' >/dev/null || die "transfer $i failed"
done
POOL="$(curl -sf -m 30 "http://127.0.0.1:$MRPC/get_transaction_pool_hashes")"
[ "$(echo "$POOL" | jq '.tx_hashes | length')" -ge 3 ] || die "the daemon's mempool holds fewer than three transactions: $POOL"
TEMPLATE="$(rpc "$MRPC" "{\"jsonrpc\":\"2.0\",\"id\":\"0\",\"method\":\"get_block_template\",\"params\":{\"wallet_address\":\"$ADDR\",\"reserve_size\":0}}")"
echo "$TEMPLATE" | jq -e '.result.status == "OK"' >/dev/null
VERSION="$("$MONEROD_BIN" --version | head -1)"
jq -n --argjson template "$TEMPLATE" --argjson mempool "$POOL" --arg monerod "$VERSION" --arg tarball "$MONEROD_TARBALL_SHA256" \
  '{note: "the real monerod regtest template (Story 19.12): get_block_template and the mempool it was made from", monerod: $monerod, monerod_tarball_sha256: $tarball, template: $template, mempool: ($mempool | {tx_hashes})}' >"$WORK/template.json"
cleanup; pids=(); sleep 2
say "template saved: $(jq -r '.template.result.height' "$WORK/template.json") height, $(jq '.mempool.tx_hashes | length' "$WORK/template.json") mempool transactions"

CMD="testnet/scripts/make_floor_fixture.sh (AGC_FLOOR_THREADS=$THREADS; P2Pool $P2POOL_VERSION $P2POOL_COMMIT; $VERSION)"
say "solving at TestNet's floor with $THREADS threads: minutes"
( cd "$REPO/node" && AGC_FLOOR_TEMPLATE="$WORK/template.json" AGC_FLOOR_DRIVER="$DRIVER" AGC_FLOOR_OUT="$OUT" AGC_FLOOR_THREADS="$THREADS" AGC_FLOOR_COMMAND="$CMD" \
  cargo test --release --locked --no-default-features -p agc_node --lib write_the_story_19_12_floor_fixture -- --ignored --nocapture --test-threads=1 )
say "fixture written to $OUT"; ls -l "$OUT"
