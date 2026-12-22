#!/bin/bash
# usage: start_case.sh <name> <portbase> <monero_fixed_difficulty> <tari_min_difficulty> <driver_threads> [target=120]
# Scratch-only harness for Story 1.8. Starts monerod (regtest), a Tari localnet node, the merge-mining proxy and the driver,
# each in its own tmux session so they can be watched read-only with `tmux attach -r -t <session>`.
set -eu
S=${SCRATCH:?set SCRATCH to your scratch directory}
NAME=$1; P=$2; MDIFF=$3; TMIN=$4; THREADS=$5; TARGET=${6:-120}
D=$S/run/$NAME; mkdir -p $D/monerod $D/node $D/proxy
XMR_ADDR=44AFFq5kSiGBoZ4NMDwYtN18obc8AemS33DBLWs3H7otXft3XjrpDtQGv7SqSsaBYBb98uNbr2VBBEt7f2wfn3RVGQBEP3A
TARI_ADDR=H4G64njjMMhKYjMvus3V5uYfi8SJqckY6Haqi58gVm3RDie9Fnb6sfQXZNBfnB54TBWccqVwFryWAJYeZaKsurkPf5R
BIN=$S/tari/target/release
DRIVER=${DRIVER:-$(cd "$(dirname "$0")" && pwd)/driver/target/release/agc_mm_driver}   # built in the repo, per README
[ -x "$DRIVER" ] || { echo "driver not built: $DRIVER" >&2; exit 1; }
export LIBRARY_PATH=$S/lib AGC_SPIKE_MIN_DIFF=$TMIN AGC_SPIKE_TARGET=$TARGET
GRPC=$((P+4))
echo "monero_fixed_difficulty=$MDIFF tari_min_difficulty=$TMIN target=$TARGET threads=$THREADS start=$(date -u +%FT%TZ)" > $D/params.txt

tmux new-session -d -s ${NAME}_monerod "$S/monero-x86_64-linux-gnu-v0.18.5.1/monerod --regtest --fixed-difficulty $MDIFF --offline --no-igd --data-dir $D/monerod --p2p-bind-port $P --rpc-bind-port $((P+1)) --zmq-rpc-bind-port $((P+2)) --non-interactive --log-level 1 2>&1 | tee $D/monerod.log"
sleep 8
tmux new-session -d -s ${NAME}_node "AGC_SPIKE_MIN_DIFF=$TMIN AGC_SPIKE_TARGET=$TARGET $BIN/minotari_node -b $D/node --network localnet --disable-splash-screen --grpc-enabled --grpc-address /ip4/127.0.0.1/tcp/$GRPC -p base_node.p2p.transport.type=tcp -p base_node.p2p.transport.tcp.listener_address=/ip4/127.0.0.1/tcp/$((P+3)) -p base_node.p2p.allow_test_addresses=true -p base_node.use_libtor=false -p base_node.http_wallet_query_service.port=$((P+6)) -p base_node.http_wallet_query_service.listen_ip=127.0.0.1"
sleep 6; tmux send-keys -t ${NAME}_node "y" Enter
sleep 6; tmux send-keys -t ${NAME}_node "y" Enter
echo "waiting for node to reach Listening (takes ~4-5 min: 120 s DHT bootstrap timeout + network-silence events)"
until tmux capture-pane -p -t ${NAME}_node | grep -q "State: Listening"; do sleep 10; done
tmux new-session -d -s ${NAME}_proxy "AGC_SPIKE_MIN_DIFF=$TMIN AGC_SPIKE_TARGET=$TARGET $BIN/minotari_merge_mining_proxy -b $D/proxy --network localnet -n -p merge_mining_proxy.use_dynamic_fail_data=false -p 'merge_mining_proxy.monerod_url=[\"http://127.0.0.1:$((P+1))\"]' -p merge_mining_proxy.base_node_grpc_address=http://127.0.0.1:$GRPC -p merge_mining_proxy.listener_address=/ip4/127.0.0.1/tcp/$((P+5)) -p merge_mining_proxy.wallet_payment_address=$TARI_ADDR -p merge_mining_proxy.wait_for_initial_sync_at_startup=false 2>&1 | tee $D/proxy.log"
sleep 10
tmux new-session -d -s ${NAME}_driver "$DRIVER http://127.0.0.1:$((P+5)) $XMR_ADDR $THREADS $D/events.jsonl 2>&1 | tee $D/driver.log"
echo "started $NAME at $(date -u +%FT%TZ)" | tee -a $D/params.txt
