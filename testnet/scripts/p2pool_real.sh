#!/usr/bin/env bash
# Story 19.16 (D-834): the REAL P2Pool (the pinned v4.18.1 release binary, fetch_p2pool_bin.sh), the pinned xmrig (fetch_xmrig.sh) and the pinned
# monerod (fetch_monerod.sh) against ONE agc_node on LocalNet's free-difficulty profile (Story 19.13b), on this machine, loopback only.
#
#   testnet/scripts/p2pool_real.sh --step 1     # P2Pool's own Tari mode (--merge-mine tari://<the node's gRPC>) pointed at agc_node, observed
#                                               # for --observe-seconds (120); record: testnet/results/story-19-16/step1.md and step1/
#   testnet/scripts/p2pool_real.sh --step 2     # P2Pool's JSON-RPC mode against the node's merge-mining port, xmrig hashing, monerod at natural
#                                               # difficulty; stops at 20 accepted AGC blocks and 5 accepted Monero blocks, or --max-minutes (180)
#   testnet/scripts/p2pool_real.sh --stop       # stop this script's tmux session (agc-p2pool) and everything in it
#
# The RUNGS (each its own attemptN.md under step<N>/; Boundaries of the spec, in order, then one this story adds and names as such):
#   1 regtest-mainnet-addr     monerod --regtest WITHOUT --fixed-difficulty, P2Pool --wallet <the repo's public regtest address, mainnet form>,
#                              its own --sidechain-config, --no-dns: the configuration the spec settles first
#   2 regtest-testnet-addr     the same, with a throwaway TESTNET address (monero-wallet-cli of the pinned tarball): "the address form P2Pool wants"
#   3 regtest-stagenet-addr    the same, with a throwaway STAGENET address
#   4 testnet-chain            monerod --testnet --offline from genesis (its own hard-fork table: RandomX only from height 1,308,737) + a testnet address
#   5 regtest-netflag-relay    ⚠️ NOT in the spec's list: monerod --regtest at natural difficulty, reached THROUGH p2pool_real_relay.py --mode netflag,
#                              which rewrites only get_info's network flags to "testnet". P2Pool and monerod are unmodified; the record names every
#                              result that rests on this rung. Leave it out with --no-relay-rung.
# The first rung on which P2Pool starts its merge-mining client is the one the step runs on; every rung before it is recorded as refused or hung.
#
# options
#   --base-port P        first port (default 28700): monerod P..P+3, the netflag relay P+4, agc_node P+10 (p2p) P+11 (gRPC) P+12 (HTTP) P+13 (merge-mining
#                        RPC), the tap relay P+14, P2Pool stratum P+20, p2p P+21
#   --observe-seconds N  step 1: how long P2Pool's Tari client is watched once it is up (default 120)
#   --max-minutes N      step 2: the time limit of the mining run (default 180)
#   --rung-wait N        seconds a rung is given to start P2Pool's merge-mining client before it is called hung (default 90)
#   --randomx-mode M     auto (default: fast if MemAvailable >= 8 GiB, else light), fast or light: xmrig's RandomX mode (recorded)
#   --threads N          xmrig threads (default 4)
#   --no-relay-rung      stop at rung 4: never use the netflag relay
#   --first-rung N       skip the rungs below N (a re-run of the tooling; the record of the story tries every rung from 1)
#   --no-long-label      step 2: skip the long-label observation (T5) after the run
#   --results DIR        write the record under DIR instead of testnet/results/story-19-16 (a smoke run of the tooling that is not the record)
#   --keep               leave the processes running at the end (tmux attach -r -t agc-p2pool; stop: p2pool_real.sh --stop)
#
# Loopback only: every process binds 127.0.0.1; monerod --offline; P2Pool --no-dns --no-upnp on a private sidechain with no peers; xmrig's only pool is
# 127.0.0.1 and no xmrig process lives 45 minutes (its donation timer fires at 49.5 minutes at the earliest). Every 30 s the script lists the TCP
# connections of its own processes and stops the run if any peer is not loopback. Needs ~6 GB of free memory, `-j 4` builds elsewhere stopped,
# and the ten-node network down (testnet/scripts/down.sh). The AGC payee keys are a throwaway wallet's, made under testnet/run/ (never committed).
# Nothing here edits P2Pool, xmrig, monerod or the node.
source "$(dirname "${BASH_SOURCE[0]}")/lib.sh"

inhibit_sleep "$@"
CMDLINE="testnet/scripts/p2pool_real.sh $*"
FIRST_RUNG=1 RES_ARG="" STEP="" BASE=28700 OBSERVE=120 MAXMIN=180 RUNGWAIT=90 RXMODE=auto THREADS=4 RELAY_RUNG=1 LONG_LABEL=1 KEEP=0 STOP_ONLY=0
while [ $# -gt 0 ]; do
  case "$1" in
    --step) [ $# -ge 2 ] || die "--step needs 1 or 2"; STEP="$2"; shift 2 ;;
    --base-port) [ $# -ge 2 ] || die "--base-port needs a value"; BASE="$2"; shift 2 ;;
    --observe-seconds) [ $# -ge 2 ] || die "--observe-seconds needs a value"; OBSERVE="$2"; shift 2 ;;
    --max-minutes) [ $# -ge 2 ] || die "--max-minutes needs a value"; MAXMIN="$2"; shift 2 ;;
    --rung-wait) [ $# -ge 2 ] || die "--rung-wait needs a value"; RUNGWAIT="$2"; shift 2 ;;
    --randomx-mode) [ $# -ge 2 ] || die "--randomx-mode needs auto, fast or light"; RXMODE="$2"; shift 2 ;;
    --threads) [ $# -ge 2 ] || die "--threads needs a value"; THREADS="$2"; shift 2 ;;
    --no-relay-rung) RELAY_RUNG=0; shift ;;
    --first-rung) [ $# -ge 2 ] || die "--first-rung needs a value"; FIRST_RUNG="$2"; shift 2 ;;
    --no-long-label) LONG_LABEL=0; shift ;;
    --keep) KEEP=1; shift ;;
    --results) [ $# -ge 2 ] || die "--results needs a directory"; RES_ARG="$2"; shift 2 ;;
    --stop) STOP_ONLY=1; shift ;;
    -h|--help) sed -n '2,/^source /{/^source /!p}' "$0"; exit 0 ;;
    *) die "unknown option: $1" ;;
  esac
done
for n in BASE OBSERVE MAXMIN RUNGWAIT THREADS FIRST_RUNG; do [[ "${!n}" =~ ^[0-9]+$ ]] || die "--$(echo "$n" | tr 'A-Z' 'a-z') must be a whole number"; done
BASE=$((10#$BASE)); [ "$BASE" -ge 1024 ] && [ "$BASE" -le 65500 ] || die "--base-port must be from 1024 to 65500"
case "$RXMODE" in auto|fast|light) ;; *) die "--randomx-mode must be auto, fast or light" ;; esac

SESSION=agc-p2pool; SESSION_T="=$SESSION"
D="$RUN/p2pool_real"
RES="${RES_ARG:-$REPO/testnet/results/story-19-16}"; mkdir -p "$RES"; RES="$(cd "$RES" && pwd)"
MP2P=$BASE; MRPC=$((BASE + 1)); MZRPC=$((BASE + 2)); MZPUB=$((BASE + 3)); NFLAG=$((BASE + 4))
AP2P=$((BASE + 10)); AGRPC=$((BASE + 11)); AHTTP=$((BASE + 12)); AMM=$((BASE + 13)); TAP=$((BASE + 14))
STRATUM=$((BASE + 20)); PP2P=$((BASE + 21))
LABEL="agc-19-16"

# ---- process control: our own windows only (never pkill -f: the tmux server's command line names this directory too) ----------------------
ours() { local c; c="$(cat "/proc/$1/comm" 2>/dev/null)" || return 1; case "$c" in agc_node*|monerod*|p2pool*|xmrig*|python3*|timeout*|bash*) return 0 ;; esac; return 1; }
window_pids() { tmux list-windows -t "$SESSION_T" -F '#{window_name} #{pane_pid}' 2>/dev/null | awk -v w="$1" '$1 == w {print $2}'; }
tree_pids() { local p="$1" c; echo "$p"; for c in $(pgrep -P "$p" 2>/dev/null); do tree_pids "$c"; done; }
stop_window() {      # stop_window NAME: SIGINT to the pane's whole tree, then TERM, then KILL; close the window
  local w="$1" pids=() p t
  # DW-2325 (Vikram V19.16-6): xmrig's run.sh loops (no process lives 45 minutes); tell the loop to end BEFORE the snapshot of pids is signalled, or a fresh xmrig starts 2 s later
  if [ "$w" = xmrig ] && [ -n "${D:-}" ] && [ -d "$D/xmrig" ]; then touch "$D/xmrig/STOP" 2>/dev/null || true; fi
  for p in $(window_pids "$w"); do mapfile -t -O "${#pids[@]}" pids < <(tree_pids "$p"); done
  [ "${#pids[@]}" -gt 0 ] || { tmux kill-window -t "=$SESSION:=$w" 2>/dev/null || true; return 0; }
  case "$w" in agc) for _ in 1 2 3; do tmux send-keys -t "=$SESSION:=$w" C-c 2>/dev/null || true; sleep 0.3; done ;; esac
  for p in "${pids[@]}"; do ours "$p" && kill -INT "$p" 2>/dev/null || true; done
  alive() { for p in "${pids[@]}"; do ours "$p" && kill -0 "$p" 2>/dev/null && return 0; done; return 1; }
  t=0; while alive && [ "$t" -lt 20 ]; do sleep 1; t=$((t + 1)); done
  for p in "${pids[@]}"; do ours "$p" && kill -TERM "$p" 2>/dev/null || true; done
  t=0; while alive && [ "$t" -lt 10 ]; do sleep 1; t=$((t + 1)); done
  for p in "${pids[@]}"; do ours "$p" && kill -KILL "$p" 2>/dev/null || true; done
  tmux kill-window -t "=$SESSION:=$w" 2>/dev/null || true
}
stop_all() {
  tmux_session_exists || return 0
  local w
  for w in xmrig p2pool tap netflag monerod agc; do stop_window "$w"; done
  tmux kill-session -t "$SESSION_T" 2>/dev/null || true
}
if [ "$STOP_ONLY" = 1 ]; then stop_all; say "stopped $SESSION"; exit 0; fi
[ "$STEP" = 1 ] || [ "$STEP" = 2 ] || die "give --step 1, --step 2 or --stop"

for tool in tmux jq curl ss sha256sum awk python3 git; do command -v "$tool" >/dev/null || die "$tool is required"; done
[[ "$D$REPO" =~ ^[A-Za-z0-9_./+@%:,-]+$ ]] || die "the state directory '$D' or the repo path has a space, quote or other shell character: use a plain path (AGC_TESTNET_RUN)"
tmux has-session -t "=agc-testnet" 2>/dev/null && die "the ten-node network (tmux session agc-testnet) is up: this run must run alone (testnet/scripts/down.sh first)"
stop_all
port_busy() { [ -n "$(ss -ltnH "( sport = :$1 )" 2>/dev/null)" ]; }
for p in $MP2P $MRPC $MZRPC $MZPUB $NFLAG $AP2P $AGRPC $AHTTP $AMM $TAP $STRATUM $PP2P; do port_busy "$p" && die "port $p is in use (pick another range with --base-port)"; done
avail_mb=$(awk '/MemAvailable/ {print int($2 / 1024)}' /proc/meminfo)
[ "$avail_mb" -ge 6144 ] || die "only $avail_mb MB of memory available: this run needs 6 GB (monerod 0.5, the node 0.5, P2Pool 1, xmrig fast 2.4 and the system); stop the loop's builds and the ten-node network first"
if [ "$RXMODE" = auto ]; then if [ "$avail_mb" -ge 8192 ]; then RXMODE=fast; else RXMODE=light; fi; fi

# ---- the programs, each pinned ------------------------------------------------------------------------------------------------------------
[ -x "$AGC_NODE" ] || die "missing $AGC_NODE: build it (cd node && CARGO_BUILD_JOBS=4 cargo build --release --no-default-features --features localnet-free-difficulty -p agc_node --bins)"
grep -qa "$FREE_DIFFICULTY_MARKER" "$AGC_NODE" || die "$AGC_NODE was built without the localnet-free-difficulty feature (Story 19.13b): build it with --features localnet-free-difficulty"
AGC_WALLET="${AGC_WALLET:-$REPO/wallet/target/release/agc-wallet}"
[ -x "$AGC_WALLET" ] || die "missing $AGC_WALLET: build it (cd wallet && cargo build --release)"
MONEROD_BIN="$(MONEROD="${MONEROD:-}" "$SCRIPTS/fetch_monerod.sh")"
MWALLET="$(dirname "$MONEROD_BIN")/monero-wallet-cli"
[ -x "$MWALLET" ] || die "the pinned monerod tarball has no monero-wallet-cli beside monerod ($MWALLET)"
P2POOL_EXE="$("$SCRIPTS/fetch_p2pool_bin.sh")"
XMRIG_EXE=""; [ "$STEP" = 1 ] || XMRIG_EXE="$("$SCRIPTS/fetch_xmrig.sh")"

# ---- clean slate ---------------------------------------------------------------------------------------------------------------------------
started=0
cleanup() { local rc=$?; if [ "$started" = 1 ] && { [ "$rc" -ne 0 ] || [ "$KEEP" = 0 ]; }; then stop_all; fi; }
trap cleanup EXIT
case "$D" in "$RUN"/p2pool_real) ;; *) die "refusing to delete '$D'" ;; esac
rm -rf "$D"; mkdir -p "$D/logs" "$D/wallets"
OUT="$RES/step$STEP"
case "$OUT" in "$RES"/step1|"$RES"/step2) ;; *) die "refusing to write '$OUT'" ;; esac
# DW-2325 (V19.16-7): a re-run into a non-empty record directory deleted the committed record silently; refuse unless the operator says so
if [ -n "$(ls -A "$OUT" 2>/dev/null)" ] && [ "${AGC_P2POOL_OVERWRITE:-0}" != 1 ]; then
  die "refusing to overwrite the non-empty record directory '$OUT': archive it, pass --results DIR for a new record, or set AGC_P2POOL_OVERWRITE=1"
fi
rm -rf "$OUT"; mkdir -p "$OUT"
START_UTC="$(date -u +%Y-%m-%dT%H:%M:%SZ)"

# ---- throwaway keys: an AGC wallet for the coinbase keys, Monero testnet and stagenet addresses (under testnet/run/, git-ignored) ----------
ACK="I understand that losing my seed means losing my coins permanently"
WPASS="throwaway-19-16-$$"
printf '%s\n%s\n%s\n' "$WPASS" "$WPASS" "$ACK" | "$AGC_WALLET" --wallet "$D/wallets/agc.wallet" --passphrase-stdin create --network local >/dev/null 2>&1 \
  || die "agc-wallet create failed (a throwaway LocalNet wallet under $D/wallets)"
printf '%s\n' "$WPASS" | "$AGC_WALLET" --wallet "$D/wallets/agc.wallet" --passphrase-stdin coinbase-keys --from 1 --count 2000 --network local >"$D/wallets/coinbase_keys.txt" 2>/dev/null \
  || die "agc-wallet coinbase-keys failed"
[ "$(wc -l <"$D/wallets/coinbase_keys.txt")" = 2000 ] || die "agc-wallet coinbase-keys did not write 2000 keys"
AGC_PAIR_ADDR="$(printf '%s\n' "$WPASS" | "$AGC_WALLET" --wallet "$D/wallets/agc.wallet" --passphrase-stdin address --network local 2>/dev/null | grep -Eo '[1-9A-HJ-NP-Za-km-z]{200,}' | head -1 || true)"
xmr_addr_for() {      # xmr_addr_for testnet|stagenet: a throwaway wallet made offline by the pinned monero-wallet-cli
  local net="$1" dir="$D/wallets/xmr-$1" a
  mkdir -p "$dir"
  a="$(cd "$dir" && timeout 120 "$MWALLET" "--$net" --offline --generate-new-wallet "$dir/w" --password '' --mnemonic-language English \
        --log-file "$dir/wallet.log" --command address </dev/null 2>/dev/null | awk '/Primary address/ {print $2}' | head -1)"
  [ -n "$a" ] || die "monero-wallet-cli did not make a $net address (see $dir/wallet.log)"
  echo "$a"
}

# ---- agc_node: LocalNet, free difficulty, merge-mining RPC on loopback, the throwaway key file ------------------------------------------------
cfg="$D/agc/localnet/config/config.toml"; mkdir -p "$(dirname "$cfg")"; : >"$cfg"
for f in a_common b_peer_seeds c_base_node_a c_base_node_b_mining_allow_methods c_base_node_c d_console_wallet \
         f_merge_mining_proxy e_validator_node h_collectibles i_indexer j_dan_wallet_daemon; do
  cat "$REPO/node/common/config/presets/$f.toml" >>"$cfg"; echo >>"$cfg"
done
AGC_LOCALNET_FREE_DIFFICULTY=1 "$AGC_NODE" -b "$D/agc" --network localnet --init --disable-splash-screen </dev/null >/dev/null 2>&1 || true
{
  echo '#!/usr/bin/env bash'
  echo "# the agc_node of the Story 19.16 run; regenerated by p2pool_real.sh"
  echo 'export AGC_LOCALNET_FREE_DIFFICULTY=1'
  printf 'exec %q -b %q --network localnet --disable-splash-screen --grpc-enabled --grpc-address %q \\\n' "$AGC_NODE" "$D/agc" "/ip4/127.0.0.1/tcp/$AGRPC"
  printf '  -p %q -p %q -p %q -p %q -p %q \\\n' base_node.p2p.transport.type=tcp \
    "base_node.p2p.transport.tcp.listener_address=/ip4/127.0.0.1/tcp/$AP2P" "base_node.p2p.public_addresses=/ip4/127.0.0.1/tcp/$AP2P" \
    base_node.p2p.allow_test_addresses=true base_node.use_libtor=false
  printf '  -p %q -p %q -p %q -p %q \\\n' "base_node.http_wallet_query_service.port=$AHTTP" base_node.http_wallet_query_service.listen_ip=127.0.0.1 \
    auto_update.check_interval=0 base_node.report_grpc_error=true
  printf '  -p %q -p %q \\\n' "base_node.merge_mining_rpc_listen_address=127.0.0.1:$AMM" "base_node.merge_mining_coinbase_keys=$D/wallets/coinbase_keys.txt"
  echo '  "$@"'
} >"$D/agc/start.sh"
started=1
tmux new-session -d -s "$SESSION" -n agc -x 220 -y 50 "exec bash $D/agc/start.sh"
tmux pipe-pane -o -t "=$SESSION:=agc" "cat >> $D/logs/agc.pane.log"
NODE_LOG="$D/agc/localnet/log/base_node/base_layer.log"
listening() { grep -aq 'State: Listening' "$D/logs/agc.pane.log" 2>/dev/null; }
say "waiting for agc_node to reach Listening (a lone node waits out its DHT bootstrap, about 120 s)"
t=0; until listening; do
  tmux list-windows -t "$SESSION_T" -F '#{window_name}' | grep -qx agc || die "agc_node exited (see $D/logs/agc.pane.log)"
  [ "$t" -lt 420 ] || die "agc_node never reached Listening (see $D/logs/agc.pane.log)"; sleep 1; t=$((t + 1))
done
grep -aq "merge-mining JSON-RPC port listens at 127.0.0.1:$AMM" "$NODE_LOG" || die "agc_node did not open its merge-mining port on 127.0.0.1:$AMM (see $NODE_LOG)"
agc_tip() { curl -sf -m 5 "http://127.0.0.1:$AHTTP/get_agc_tip" 2>/dev/null || echo '{}'; }
say "agc_node up: gRPC 127.0.0.1:$AGRPC, merge-mining RPC 127.0.0.1:$AMM, tip $(agc_tip | jq -c '{height,hash}')"

# the tap: P2Pool -> TAP -> the node's merge-mining port (step 2); its log is the request log of the run
tmux new-window -d -t "$SESSION_T:" -n tap "exec python3 $SCRIPTS/p2pool_real_relay.py --mode tap --listen-port $TAP --upstream-port $AMM --log $D/logs/tap.jsonl"
TIMEOUT=20 wait_for port_busy "$TAP" || die "the tap relay did not listen on $TAP"

# ---- one rung ----------------------------------------------------------------------------------------------------------------------------
monero_rpc() { local p="${2:-}"; [ -n "$p" ] || p='{}'; curl -sf -m 10 "http://127.0.0.1:$MRPC/json_rpc" -d "{\"jsonrpc\":\"2.0\",\"id\":\"0\",\"method\":\"$1\",\"params\":$p}"; }
start_monerod() {      # start_monerod regtest|testnet
  stop_window monerod
  rm -rf "$D/monerod"; mkdir -p "$D/monerod"
  cat >"$D/monerod.sh" <<EOF
#!/usr/bin/env bash
# natural difficulty: NO --fixed-difficulty (the epic: "not --regtest --fixed-difficulty")
exec "$MONEROD_BIN" --$1 --offline --no-igd --data-dir "$D/monerod" \\
  --p2p-bind-ip 127.0.0.1 --p2p-bind-port $MP2P --rpc-bind-ip 127.0.0.1 --rpc-bind-port $MRPC \\
  --zmq-rpc-bind-ip 127.0.0.1 --zmq-rpc-bind-port $MZRPC --zmq-pub tcp://127.0.0.1:$MZPUB \\
  --non-interactive --log-level 0 --disable-rpc-ban
EOF
  tmux new-window -d -t "$SESSION_T:" -n monerod "exec bash $D/monerod.sh"
  tmux pipe-pane -o -t "=$SESSION:=monerod" "cat >> $D/logs/monerod-$1.pane.log"
  TIMEOUT=60 wait_for monero_rpc get_info || die "monerod --$1 did not come up (see $D/logs/monerod-$1.pane.log)"
}
write_sidechain() {   # write_sidechain FILE MIN_DIFF
  printf '{\n\t"name": "agc-19-16-private",\n\t"password": "agc-19-16-throwaway",\n\t"block_time": 10,\n\t"min_diff": %s,\n\t"pplns_window": 2160,\n\t"uncle_penalty": 20\n}\n' "$2" >"$1"
}
P2POOL_ARGS=()
start_p2pool() {      # start_p2pool DATADIR RPC_PORT WALLET MIN_DIFF MERGE_HOST MERGE_LABEL LOGLEVEL
  local dd="$1"
  stop_window p2pool
  rm -rf "$dd"; mkdir -p "$dd"
  write_sidechain "$dd/sidechain_config.json" "$4"
  P2POOL_ARGS=(--wallet "$3" --host 127.0.0.1 --rpc-port "$2" --zmq-port "$MZPUB" --stratum "127.0.0.1:$STRATUM" --p2p "127.0.0.1:$PP2P"
               --no-dns --no-upnp --light-mode --no-color --data-dir "$dd/" --sidechain-config "$dd/sidechain_config.json" --loglevel "$7"
               --merge-mine "$5" "$6")
  { echo '#!/usr/bin/env bash'; printf 'cd %q\n' "$dd"; printf 'exec %q' "$P2POOL_EXE"; printf ' %q' "${P2POOL_ARGS[@]}"; echo; } >"$dd/start.sh"
  tmux new-window -d -t "$SESSION_T:" -n p2pool "bash $dd/start.sh; echo \"p2pool exited with status \$?\" >> $dd/exit.txt; sleep 600"
  tmux pipe-pane -o -t "=$SESSION:=p2pool" "cat >> $dd/console.log"
}
p2pool_pid() { local p; for p in $(window_pids p2pool); do tree_pids "$p"; done | while read -r q; do [ "$(cat "/proc/$q/comm" 2>/dev/null)" = p2pool ] && echo "$q"; done | head -1; }
mm_up() { grep -aqE 'MergeMiningClient(Tari|JSON_RPC)' "$1/p2pool.log" 2>/dev/null; }
RUNG_USED=""; RUNG_DIR=""; RUNG_NET=""; RUNG_WALLET=""; RUNG_RPC=""; RUNG_MINDIFF=""
try_rung() {          # try_rung N NAME CHAIN WALLET RPC_PORT MIN_DIFF NOTE
  local n="$1" name="$2" chain="$3" wallet="$4" rpc="$5" mindiff="$6" note="$7" dd="$D/p2pool-rung$1" t=0 verdict="" pid cpu=""
  local merge_host merge_label loglevel
  if [ "$n" -lt "$FIRST_RUNG" ]; then say "rung $n ($name): skipped (--first-rung $FIRST_RUNG)"; return 1; fi
  if [ "$STEP" = 1 ]; then merge_host="tari://127.0.0.1:$AGRPC"; merge_label="$LABEL"; loglevel=5
  else merge_host="127.0.0.1:$TAP"; merge_label="$LABEL"; loglevel=3; fi
  say "rung $n ($name): monerod --$chain, wallet ${wallet:0:12}.., min_diff $mindiff"
  start_monerod "$chain"
  if [ "$rpc" = "$NFLAG" ]; then
    stop_window netflag
    tmux new-window -d -t "$SESSION_T:" -n netflag "exec python3 $SCRIPTS/p2pool_real_relay.py --mode netflag --as testnet --listen-port $NFLAG --upstream-port $MRPC --log $D/logs/netflag.jsonl"
    TIMEOUT=20 wait_for port_busy "$NFLAG" || die "the netflag relay did not listen on $NFLAG"
  fi
  local info; info="$(monero_rpc get_info | jq -c '.result | {height, difficulty, mainnet, testnet, stagenet, nettype, synchronized}')"
  start_p2pool "$dd" "$rpc" "$wallet" "$mindiff" "$merge_host" "$merge_label" "$loglevel"
  while :; do
    if mm_up "$dd"; then verdict=STARTED; break; fi
    if [ -f "$dd/exit.txt" ]; then verdict=REFUSED; break; fi
    if [ "$t" -ge "$RUNGWAIT" ]; then
      verdict=HUNG; pid="$(p2pool_pid)"
      [ -z "$pid" ] || cpu="$(ps -o pcpu=,etimes= -p "$pid" | awk '{print $1 " % CPU over " $2 " s"}')"
      break
    fi
    sleep 1; t=$((t + 1))
  done
  {
    echo "# Step $STEP, rung $n: $name"
    echo
    echo "- When: $(date -u +%Y-%m-%dT%H:%M:%SZ), after ${t} s. Verdict: **$verdict**${cpu:+ (P2Pool at $cpu: it never left its start-up)}"
    echo "- $note"
    echo "- monerod: \`--$chain --offline\`, no \`--fixed-difficulty\`; its \`get_info\` as monerod answered it: \`$info\`"
    [ "$rpc" != "$NFLAG" ] || echo "- ⚠️ P2Pool reached monerod through \`p2pool_real_relay.py --mode netflag --as testnet\` (it rewrites get_info's network flags only; log \`logs/netflag.jsonl\`)"
    echo "- P2Pool command (the pinned release binary, unmodified):"
    echo
    echo '```'
    printf '%q' "$P2POOL_EXE"; printf ' %q' "${P2POOL_ARGS[@]}"; echo
    echo '```'
    echo
    echo "P2Pool's log, the lines that decide it (verbatim; RandomX large-page warnings left out):"
    echo
    echo '```'
    grep -av 'large pages' "$dd/p2pool.log" 2>/dev/null | grep -aE 'panic|monerod is on|network type|Mining to|MergeMiningClient|uses chain_id|GetTipInfo|GetNewBlockTemplate|SubmitBlock|error|Error|ERROR|WARN|parsed block header|old seed|SideChain min diff' | head -60 || true
    [ ! -f "$dd/exit.txt" ] || cat "$dd/exit.txt"
    grep -a 'panic at' "$dd/console.log" 2>/dev/null | head -3 || true
    echo '```'
  } >"$OUT/attempt$n.md"
  mkdir -p "$OUT/attempt$n-logs"
  cp "$dd/p2pool.log" "$OUT/attempt$n-logs/p2pool.log" 2>/dev/null || true
  cp "$dd/sidechain_config.json" "$OUT/attempt$n-logs/" 2>/dev/null || true
  say "rung $n ($name): $verdict"
  if [ "$verdict" = STARTED ]; then
    RUNG_USED="$n $name"; RUNG_DIR="$dd"; RUNG_NET="$chain"; RUNG_WALLET="$wallet"; RUNG_RPC="$rpc"; RUNG_MINDIFF="$mindiff"
    return 0
  fi
  stop_window p2pool; stop_window netflag
  return 1
}

XMR_TESTNET="$(xmr_addr_for testnet)"; XMR_STAGENET="$(xmr_addr_for stagenet)"
try_rung 1 regtest-mainnet-addr regtest "$XMR_ADDR" "$MRPC" 100000 "The spec's settled configuration: the repository's public regtest address (mainnet form, lib.sh XMR_ADDR); a mainnet sidechain needs min_diff >= 100000 (side_chain.cpp:2605-2612 at the pin)." \
|| try_rung 2 regtest-testnet-addr regtest "$XMR_TESTNET" "$MRPC" 1000 "The address form: a throwaway TESTNET address (the pinned monero-wallet-cli, offline)." \
|| try_rung 3 regtest-stagenet-addr regtest "$XMR_STAGENET" "$MRPC" 1000 "The address form: a throwaway STAGENET address." \
|| try_rung 4 testnet-chain testnet "$XMR_TESTNET" "$MRPC" 1000 "A private Monero TESTNET from genesis (monerod --testnet --offline): its hard-fork table reaches RandomX only at height 1,308,737 (pins.md, T0)." \
|| { [ "$RELAY_RUNG" = 1 ] && try_rung 5 regtest-netflag-relay regtest "$XMR_TESTNET" "$NFLAG" 1000 "⚠️ Not in the spec's rung list: monerod --regtest at natural difficulty, reached through the netflag relay that tells P2Pool the chain is testnet. P2Pool and monerod are unmodified."; } \
|| true

versions_json() {
  jq -n --arg head "$(git -C "$REPO" rev-parse HEAD 2>/dev/null || echo unknown)" \
    --argjson dirty "$(git -C "$REPO" status --porcelain 2>/dev/null | wc -l)" \
    --arg agc "$(sha256sum "$AGC_NODE" | cut -d' ' -f1)" --arg monerod "$(sha256sum "$MONEROD_BIN" | cut -d' ' -f1)" \
    --arg p2pool "$(sha256sum "$P2POOL_EXE" | cut -d' ' -f1)" --arg xmrig "$([ -z "$XMRIG_EXE" ] || sha256sum "$XMRIG_EXE" | cut -d' ' -f1)" \
    --arg monerod_v "$("$MONEROD_BIN" --version 2>/dev/null | head -1)" --arg p2pool_v "$("$P2POOL_EXE" --version 2>/dev/null | head -1)" \
    --arg xmrig_v "$([ -z "$XMRIG_EXE" ] || "$XMRIG_EXE" --version 2>/dev/null | head -1)" \
    --arg script "$(sha256sum "$0" | cut -d' ' -f1)" --arg relay "$(sha256sum "$SCRIPTS/p2pool_real_relay.py" | cut -d' ' -f1)" \
    --arg cpu "$(awk -F': ' '/model name/ {print $2; exit}' /proc/cpuinfo)" --argjson nproc "$(nproc)" \
    --argjson mem_mb "$(awk '/MemTotal/ {print int($2 / 1024)}' /proc/meminfo)" --argjson avail_mb "$avail_mb" --arg host "$(hostname)" \
    '{repo_head: $head, repo_uncommitted_lines: $dirty, agc_node_sha256: $agc, monerod_sha256: $monerod, p2pool_sha256: $p2pool, xmrig_sha256: $xmrig,
      monerod_version: $monerod_v, p2pool_version: $p2pool_v, xmrig_version: $xmrig_v, p2pool_real_sh_sha256: $script, relay_sha256: $relay,
      machine: {host: $host, cpu: $cpu, nproc: $nproc, mem_total_mb: $mem_mb, mem_available_mb_at_start: $avail_mb}}'
}

# Every TCP connection of this run's processes whose peer is not loopback (the run stops on the first one).
run_pids() { local w p; for w in agc monerod p2pool xmrig tap netflag; do for p in $(window_pids "$w"); do tree_pids "$p"; done; done; }
public_conns() {
  local pids; pids="$(run_pids | sort -u | paste -sd'|')"; [ -n "$pids" ] || return 0
  ss -tnpH 2>/dev/null | grep -E "pid=($pids)," | awk '{print $5 " " $6}' | grep -vE '^(127\.|\[::1\]|\[::ffff:127\.)' || true
  # DW-2325 (V19.16-5): UDP too (DNS, DHT, SSDP): a socket of this run with a non-loopback peer, or one bound beyond loopback
  ss -uanpH 2>/dev/null | grep -E "pid=($pids)," | awk '{print "udp " $4 " -> " $5 " " $6}' | grep -vE ' (127\.[0-9.]+|\[::1\]|\[::ffff:127\.[0-9.]+):[0-9*]+ -> (127\.[0-9.]+:[0-9*]+|\[::1\]:[0-9*]+|\*:\*|0\.0\.0\.0:\*|\[::\]:\*) ' || true
}
nonloop_listeners() {
  local pids; pids="$(run_pids | sort -u | paste -sd'|')"; [ -n "$pids" ] || return 0
  ss -ltnpH 2>/dev/null | grep -E "pid=($pids)," | awk '{print $4 " " $6}' | grep -vE '^(127\.|\[::1\]|\[::ffff:127\.)' || true
}

# ======================================== STEP 1: P2Pool's Tari mode against agc_node ========================================================
if [ "$STEP" = 1 ]; then
  if [ -n "$RUNG_USED" ]; then
    say "P2Pool's Tari client is up on rung $RUNG_USED: watching it for $OBSERVE s"
    sleep "$OBSERVE"
  fi
  # The node's own answer to each Tari method P2Pool's Tari client calls (src/merge_mining_client_tari.cpp at the pin), asked directly with an empty
  # request message over gRPC (HTTP/2, prior knowledge): P2Pool v4.18.1 logs only the status MESSAGE, which may be empty.
  GRPC_PROBE=""
  if [ -n "$RUNG_USED" ]; then
    printf '\0\0\0\0\0' >"$D/empty.grpc"
    for meth in GetTipInfo GetNewBlockTemplateWithCoinbases SubmitBlock; do
      hdr="$(curl -s -m 10 --http2-prior-knowledge -H 'content-type: application/grpc' -H 'te: trailers' --data-binary @"$D/empty.grpc" \
             -D - -o /dev/null "http://127.0.0.1:$AGRPC/tari.rpc.BaseNode/$meth" 2>&1 | tr -d '\r' | grep -iE '^(HTTP/|grpc-status|grpc-message)' | paste -sd' ' - || true)"
      GRPC_PROBE+="| \`$meth\` | ${hdr:-no answer} |"$'\n'
    done
  fi
  pubc="$(public_conns)"; listn="$(nonloop_listeners)"
  {
    echo "# Story 19.16, step 1: P2Pool's own \`--merge-mine tari://\` mode pointed at agc_node"
    echo
    echo "Made by \`$CMDLINE\` from $START_UTC to $(date -u +%Y-%m-%dT%H:%M:%SZ). \`[CANDIDATE]\`; nothing here clears I-9."
    echo
    echo "- Programs: \`$(versions_json | jq -c '{repo_head, agc_node_sha256, p2pool_sha256, p2pool_version, monerod_version}')\`"
    echo "- Rungs tried (each \`step1/attemptN.md\`): $(ls "$OUT"/attempt*.md 2>/dev/null | xargs -n1 basename | paste -sd' ' -)"
    echo "- The rung P2Pool's merge-mining client started on: ${RUNG_USED:-none: P2Pool never reached its merge-mining client, so no gRPC call reached agc_node}"
    echo "- Non-loopback connections of the run's processes: ${pubc:-none}; non-loopback listeners: ${listn:-none}"
    echo
    if [ -n "$RUNG_USED" ]; then
      echo "## P2Pool's Tari client, verbatim (loglevel 5)"
      echo
      echo "The first 15 lines (the whole log is \`step1/p2pool-tari.log\`):"
      echo
      echo '```'
      grep -aE 'MergeMiningClientTari' "$RUNG_DIR/p2pool.log" | head -15 || true
      echo '```'
      echo
      echo "Every distinct line of P2Pool's Tari client over the $OBSERVE s, with its count (timestamps cut):"
      echo
      echo '```'
      grep -aE 'MergeMiningClientTari' "$RUNG_DIR/p2pool.log" | sed -E 's/^[A-Z]+ +[0-9-]+ [0-9:.]+ //' | sort | uniq -c | sort -rn | head -20 || true
      echo '```'
      echo
      echo "## agc_node's answer to each Tari method, asked directly (an empty request over gRPC, HTTP/2; status and message as the node sent them)"
      echo
      echo "| method | the node's answer |"
      echo "|---|---|"
      printf '%s' "$GRPC_PROBE"
      echo
      echo "What agc_node logged in the same window for those methods (\`grpc.log\`, and \`base_layer.log\` lines naming one, its configuration dump left out):"
      echo
      echo '```'
      grep -aE 'GetTipInfo|GetNewBlockTemplateWithCoinbases|SubmitBlock|get_tip_info|get_new_block_template_with_coinbases|submit_block' \
        "$D/agc/localnet/log/base_node/grpc.log" "$NODE_LOG" 2>/dev/null | grep -av 'Using base node configuration' | tail -40 || true
      echo '```'
      echo "(Nothing above means the node logged nothing for those calls.)"
    fi
    echo
    echo "## Consequence for Story 4.6"
    echo
    echo "_Written by the person who read this record (see the story's README)._"
  } >"$RES/step1.md"
  [ -z "$RUNG_DIR" ] || cp "$RUNG_DIR/p2pool.log" "$OUT/p2pool-tari.log"
  grep -a '\[agc::' "$NODE_LOG" >"$OUT/agc-node-agc.log" 2>/dev/null || true
  cp "$D/agc/localnet/log/base_node/grpc.log" "$OUT/agc-node-grpc.log" 2>/dev/null || true
  versions_json >"$OUT/versions.json"
  say "step 1 recorded: ${RES#$REPO/}/step1.md"
  exit 0
fi

# ======================================== STEP 2: the mining run =============================================================================
RUNOUT="$OUT/run"; mkdir -p "$RUNOUT"
if [ -z "$RUNG_USED" ]; then
  versions_json >"$OUT/versions.json"
  jq -n --arg cmd "$CMDLINE" --arg start "$START_UTC" --arg end "$(date -u +%Y-%m-%dT%H:%M:%SZ)" --slurpfile v "$OUT/versions.json" \
    '{command: $cmd, start: $start, end: $end, rung: null, stop_reason: "no rung started P2Pool merge-mining client", versions: $v[0]}' >"$RUNOUT/meta.json"
  say "no rung started P2Pool's merge-mining client: the record is the attempts under ${OUT#$REPO/}; no mining run"
  python3 "$SCRIPTS/p2pool_real_report.py" --results "$RES" || true
  exit 0
fi

# xmrig: the pool is P2Pool's loopback stratum and nothing else; one process never lives 45 minutes (the donation timer: pins.md)
mkdir -p "$D/xmrig"
rm -f "$D/xmrig/STOP"
# xmrig reads ~/.xmrig.json (and others) when no --config is given: pin its config to an empty file of ours (DW-2325, V19.16-5), so a stray config cannot add a pool
printf '{"autosave": false}\n' >"$D/xmrig/config.json"
cat >"$D/xmrig/run.sh" <<EOF
#!/usr/bin/env bash
cd $D/xmrig
while [ ! -e $D/xmrig/STOP ]; do
  # --foreground: without it timeout puts xmrig in a background process group, and xmrig's first touch of the terminal stops it (SIGTTOU)
  timeout --foreground -k 30 -s INT 2700 $XMRIG_EXE -o 127.0.0.1:$STRATUM -u x -a rx/0 --coin XMR -k --randomx-mode=$RXMODE -t $THREADS --no-color \\
    --randomx-no-rdmsr --no-huge-pages --print-time 30 --config $D/xmrig/config.json --log-file $D/logs/xmrig.log </dev/null
  echo "[\$(date -u +%FT%TZ)] xmrig exited (\$?): restarting (no process lives 45 minutes)" >> $D/logs/xmrig.log
  sleep 2
done
EOF
tmux new-window -d -t "$SESSION_T:" -n xmrig "exec bash $D/xmrig/run.sh"
say "xmrig started: $THREADS threads, RandomX $RXMODE mode, pool 127.0.0.1:$STRATUM (attach read-only: tmux attach -r -t $SESSION)"

P2LOG="$RUNG_DIR/p2pool.log"
count() { local n; n="$(grep -ac "$1" "$2" 2>/dev/null)" || true; echo "${n:-0}"; }
sample() {
  local mi at
  mi="$(monero_rpc get_info | jq -c '.result | {height, difficulty}' 2>/dev/null || echo '{}')"
  at="$(agc_tip | jq -c '{height, hash, health}' 2>/dev/null || echo '{}')"
  jq -nc --argjson t "$(date +%s)" --argjson m "$mi" --argjson a "$at" \
    --argjson agc_accepted "$(count 'merge-mined block accepted from P2Pool' "$NODE_LOG")" \
    --argjson xmr_accepted "$(count 'submit_block: BLOCK ACCEPTED' "$P2LOG")" \
    --argjson aux_found "$(count 'found an aux block' "$P2LOG")" --argjson main_found "$(count 'found a mainchain block' "$P2LOG")" \
    --argjson aux_diff "$(tail -n 200 "$D/logs/tap.jsonl" 2>/dev/null | jq -s '[.[] | select(.aux_diff != null) | .aux_diff] | last // null')" \
    '{t: $t, monerod: $m, agc: $a, agc_accepted: $agc_accepted, xmr_accepted: $xmr_accepted, aux_found: $aux_found, main_found: $main_found, aux_diff: $aux_diff}' \
    >>"$RUNOUT/series.jsonl"
}
deadline=$(( $(date +%s) + MAXMIN * 60 )); stop_reason=""
sample
while :; do
  sleep 30
  sample
  last="$(tail -1 "$RUNOUT/series.jsonl")"
  pubc="$(public_conns)"
  if [ -n "$pubc" ]; then stop_reason="a process of the run connected beyond loopback: $pubc"; break; fi
  if [ "$(jq '.agc_accepted' <<<"$last")" -ge 20 ] && [ "$(jq '.xmr_accepted' <<<"$last")" -ge 5 ]; then stop_reason="20 accepted AGC blocks and 5 accepted Monero blocks"; break; fi
  if [ "$(date +%s)" -ge "$deadline" ]; then stop_reason="the time limit ($MAXMIN min)"; break; fi
  for w in agc monerod p2pool tap; do tmux list-windows -t "$SESSION_T" -F '#{window_name}' | grep -qx "$w" || stop_reason="the $w window is gone"; done
  [ -f "$RUNG_DIR/exit.txt" ] && stop_reason="P2Pool exited: $(cat "$RUNG_DIR/exit.txt")"
  [ -z "$stop_reason" ] || break
  say "$(jq -c '{monero_height: .monerod.height, monero_diff: .monerod.difficulty, agc_height: .agc.height, aux_diff, agc_accepted, xmr_accepted}' <<<"$last")"
done
END_UTC="$(date -u +%Y-%m-%dT%H:%M:%SZ)"
say "stopping the mining run: $stop_reason"
listn="$(nonloop_listeners)"
stop_window xmrig

# the chains' own answers, read before anything stops
mkdir -p "$RUNOUT/final"
monero_rpc get_info >"$RUNOUT/final/monerod_get_info.json" || true
mh="$(jq '.result.height' "$RUNOUT/final/monerod_get_info.json" 2>/dev/null || echo 1)"
monero_rpc get_block_headers_range "{\"start_height\":0,\"end_height\":$((mh - 1))}" | jq '.result.headers | map({height, hash, difficulty, timestamp, major_version, reward, num_txes})' >"$RUNOUT/final/monerod_headers.json" || true
agc_tip >"$RUNOUT/final/agc_tip.json"

# T5: one observation of the long label (D-858): P2Pool given the throwaway wallet's pair address as its label
if [ "$LONG_LABEL" = 1 ] && [ -n "$AGC_PAIR_ADDR" ]; then
  stop_window p2pool
  say "the long-label observation: P2Pool given a ${#AGC_PAIR_ADDR}-character label for 60 s"
  before="$(wc -l <"$D/logs/tap.jsonl")"
  start_p2pool "$D/p2pool-longlabel" "$RUNG_RPC" "$RUNG_WALLET" "$RUNG_MINDIFF" "127.0.0.1:$TAP" "$AGC_PAIR_ADDR" 3
  sleep 60
  tail -n +"$((before + 1))" "$D/logs/tap.jsonl" | jq -c 'select(.method == "merge_mining_get_aux_block")' | head -20 >"$RUNOUT/long_label_requests.jsonl" || true
  jq -n --argjson n "${#AGC_PAIR_ADDR}" '{label_chars: $n}' >"$RUNOUT/long_label.json"
  cp "$D/p2pool-longlabel/p2pool.log" "$RUNOUT/p2pool-longlabel.log" 2>/dev/null || true
fi
stop_all; started=0

# keep the logs beside the record; any over 2 MB is gzipped
cp "$P2LOG" "$RUNOUT/p2pool.log"; cp "$RUNG_DIR/sidechain_config.json" "$RUNOUT/"
grep -a 'agc::merge_mining_rpc' "$NODE_LOG" >"$RUNOUT/agc-node-merge-mining.log" || true
grep -a '\[agc::' "$NODE_LOG" >"$RUNOUT/agc-node-agc.log" || true
# tap.jsonl is the mining run's requests only; the long-label minute's are in tap-longlabel.jsonl
if [ -n "${before:-}" ]; then
  head -n "$before" "$D/logs/tap.jsonl" >"$RUNOUT/tap.jsonl"; tail -n +"$((before + 1))" "$D/logs/tap.jsonl" >"$RUNOUT/tap-longlabel.jsonl"
else cp "$D/logs/tap.jsonl" "$RUNOUT/tap.jsonl"; fi; [ ! -f "$D/logs/netflag.jsonl" ] || cp "$D/logs/netflag.jsonl" "$RUNOUT/netflag.jsonl"
cp "$D/logs/xmrig.log" "$RUNOUT/xmrig.log" 2>/dev/null || true
cp "$D/logs/monerod-$RUNG_NET.pane.log" "$RUNOUT/monerod.log" 2>/dev/null || true
find "$RUNOUT" -type f -size +2M ! -name '*.gz' -exec gzip -9 {} \;
versions_json >"$OUT/versions.json"
jq -n --arg cmd "$CMDLINE" --arg start "$START_UTC" --arg end "$END_UTC" --arg rung "$RUNG_USED" --arg net "$RUNG_NET" --arg stop "$stop_reason" \
  --arg rx "$RXMODE" --argjson threads "$THREADS" --argjson min_diff "$RUNG_MINDIFF" --arg listen "${listn:-}" --slurpfile v "$OUT/versions.json" \
  --argjson ports "$(jq -n --argjson m "$MRPC" --argjson g "$AGRPC" --argjson h "$AHTTP" --argjson mm "$AMM" --argjson tap "$TAP" --argjson s "$STRATUM" '{monerod_rpc: $m, agc_grpc: $g, agc_http: $h, agc_merge_mining: $mm, tap: $tap, stratum: $s}')" \
  '{command: $cmd, start: $start, end: $end, rung: $rung, monero_chain: $net, stop_reason: $stop, randomx_mode: $rx, xmrig_threads: $threads,
    sidechain_min_diff: $min_diff, nonloopback_listeners: $listen, ports: $ports, versions: $v[0]}' >"$RUNOUT/meta.json"
python3 "$SCRIPTS/p2pool_real_report.py" --results "$RES"
say "step 2 recorded: ${RES#$REPO/}/README.md"
