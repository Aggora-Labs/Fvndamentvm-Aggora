#!/usr/bin/env bash
# DATED RECORD (Story 4.2, D-114): a demonstration of agc_node beside an unmodified Tari node. Only the agc_node probe was migrated to
# /get_agc_tip; nothing else here is maintained as live.
# Story 4.2: mine AGC alongside Tari in ONE Monero coinbase, on this machine, with real processes:
#   monerod v0.18.5.1 (regtest, difficulty 1)  +  an UNMODIFIED Tari v6.0.0 node (localnet)  +  agc_node (localnet)
# and testnet/tools/dual_aux_pool, a stand-in for a merge-mining pool, that builds the Monero coinbase's merge-mining tag the way
# P2Pool does (tari_core's tag code, the same code both nodes verify with) and hands each chain its own block.
#
#   testnet/scripts/dual_aux.sh --tari --agc --monero regtest
#
# options
#   --tari            run the Tari node: the both-chains cases (Tari and AGC accept the same Monero block) and the cross-chain refusal
#   --agc             run agc_node: AGC alone accepted, a wrong chain id refused, a merkle path that does not tie refused
#                     (the driver is built against Tari's crates, so even this run needs git and github.com for Tari's repository
#                     on first use)
#   --monero regtest  the only Monero network supported (a regtest monerod at fixed difficulty 1)
#   --build           cargo build --release agc_node first (needs the node/ toolchain); the Tari node and the driver are built
#                     from Tari's repository on first use (fetch_tari.sh, build_dual_aux_pool.sh: ~20-30 min cold)
#   --keep            leave the three processes running afterwards, if the run passed (watch: tmux attach -r -t agc-dual-aux)
#   --up-only         start the processes, wait until they are Listening and stop there (for running the driver by hand)
#   --base-port P     first port (default 28500: monerod P..P+2, Tari P+10..P+12, AGC P+20..P+22)
#   --scenario NAME   run only this scenario (repeatable); default: all that the chosen chains allow
# Both chains are localnet, and localnet difficulty is 1: **no proof-of-work is exercised** (docs/operations/private-testnet.md section 6).
# What is real is verification: monerod, the Tari node and agc_node each verify the Monero block, the RandomX hash and the
# merge-mining tag and merkle path themselves. Needs ~1.5 GB free RAM. Exit status 0 only if every check passed.
source "$(dirname "${BASH_SOURCE[0]}")/lib.sh"

inhibit_sleep "$@"
CMDLINE="testnet/scripts/dual_aux.sh $*"      # recorded in the result: a --scenario subset must not read as a full run
WANT_TARI=0 WANT_AGC=0 MONERO="" BUILD=0 KEEP=0 UP_ONLY=0 BASE=28500 SCENARIOS=()
while [ $# -gt 0 ]; do
  case "$1" in
    --tari) WANT_TARI=1; shift ;;
    --agc) WANT_AGC=1; shift ;;
    --monero) [ $# -ge 2 ] || die "--monero needs a value"; MONERO="$2"; shift 2 ;;
    --build) BUILD=1; shift ;;
    --keep) KEEP=1; shift ;;
    --up-only) UP_ONLY=1; KEEP=1; shift ;;
    --base-port) [ $# -ge 2 ] || die "--base-port needs a value"; BASE="$2"; shift 2 ;;
    --scenario) [ $# -ge 2 ] || die "--scenario needs a value"; SCENARIOS+=(--scenario "$2"); shift 2 ;;
    -h|--help) sed -n '2,/^source /{/^source /!p}' "$0"; exit 0 ;;
    *) die "unknown option: $1" ;;
  esac
done
[ "${MONERO:-regtest}" = regtest ] || die "--monero $MONERO: only 'regtest' is supported"
[ "$WANT_TARI" = 1 ] || [ "$WANT_AGC" = 1 ] || die "give --tari, --agc or both"
[[ "$BASE" =~ ^[0-9]+$ ]] && BASE=$((10#$BASE)) && [ "$BASE" -ge 1024 ] && [ "$BASE" -le 65500 ] || die "--base-port must be an integer from 1024 to 65500"

SESSION=agc-dual-aux; SESSION_T="=$SESSION"      # its own tmux session: a running 4.1 network (agc-testnet) is left alone
D="$RUN/dual_aux"
[[ "$D$REPO" =~ ^[A-Za-z0-9_./+@%:,-]+$ ]] || die "the state directory '$D' or the repo path has a space, quote or other shell character: use a plain path (AGC_TESTNET_RUN)"
for tool in tmux jq curl ss git sha256sum bzip2 awk cargo; do command -v "$tool" >/dev/null || die "$tool is required"; done

MP2P=$BASE; MRPC=$((BASE + 1)); MZMQ=$((BASE + 2))
TP2P=$((BASE + 10)); TGRPC=$((BASE + 11)); THTTP=$((BASE + 12))
AP2P=$((BASE + 20)); AGRPC=$((BASE + 21)); AHTTP=$((BASE + 22))

stop_all() {      # our own three windows only, never another session's (and never `pkill -f`: the tmux server's command line names this directory too)
  tmux_session_exists || return 0
  local pids=() win pid p t
  while read -r win pid; do case "$win" in tari|agc|monerod) pids+=("$pid") ;; esac; done \
    < <(tmux list-windows -t "$SESSION_T" -F '#{window_name} #{pane_pid}')
  for win in tari agc monerod; do tmux send-keys -t "=$SESSION:=$win" C-c 2>/dev/null || true; done
  for win in tari agc; do sleep 0.3; tmux send-keys -t "=$SESSION:=$win" C-c C-c 2>/dev/null || true; done
  ours() { local c; c="$(cat "/proc/$1/comm" 2>/dev/null)" || return 1; case "$c" in agc_node*|minotari_node*|monerod*) return 0 ;; esac; return 1; }
  alive() { for p in "${pids[@]}"; do ours "$p" && kill -0 "$p" 2>/dev/null && return 0; done; return 1; }
  t=0; while alive && [ "$t" -lt 20 ]; do sleep 1; t=$((t + 1)); done
  for p in "${pids[@]}"; do if ours "$p"; then kill "$p" 2>/dev/null || true; fi; done
  t=0; while alive && [ "$t" -lt 10 ]; do sleep 1; t=$((t + 1)); done
  for p in "${pids[@]}"; do if ours "$p"; then kill -9 "$p" 2>/dev/null || true; fi; done
  tmux kill-session -t "$SESSION_T" 2>/dev/null || true
}
stop_all
port_busy() { [ -n "$(ss -ltnH "( sport = :$1 )" 2>/dev/null)" ]; }
for p in $MP2P $MRPC $MZMQ; do port_busy "$p" && die "port $p is in use (pick another range with --base-port)"; done
[ "$WANT_TARI" = 0 ] || for p in $TP2P $TGRPC $THTTP; do port_busy "$p" && die "port $p is in use (pick another range with --base-port)"; done
[ "$WANT_AGC" = 0 ] || for p in $AP2P $AGRPC $AHTTP; do port_busy "$p" && die "port $p is in use (pick another range with --base-port)"; done
avail_mb=$(awk '/MemAvailable/ {print int($2 / 1024)}' /proc/meminfo)
[ "$avail_mb" -ge 1500 ] || die "only $avail_mb MB of memory available, this needs ~1.5 GB (stop the loop's dev sessions or the 4.1 network: testnet/scripts/down.sh)"

# ---- binaries ---------------------------------------------------------------------------------------------------
if [ "$BUILD" = 1 ] && [ "$WANT_AGC" = 1 ]; then
  say "building agc_node"
  (cd "$REPO/node" && env $(cargo_env) cargo build --release --locked -p agc_node)   # the package set up.sh builds: the same artifacts are reused
fi
if [ "$WANT_AGC" = 1 ]; then
  [ -x "$AGC_NODE" ] || die "missing $AGC_NODE: build it ((cd node && $(cargo_env) cargo build --release --locked -p agc_node)) or pass --build"
  # The newest change under node/: the last commit touching it, or an uncommitted edit (modified or new file) that is newer.
  node_newest="$(git -C "$REPO" log -1 --format=%ct -- node 2>/dev/null || true)"; node_newest="${node_newest:-0}"
  while IFS= read -r f; do
    t="$(stat -c %Y "$REPO/$f" 2>/dev/null || true)"; [ -z "$t" ] || [ "$t" -le "$node_newest" ] || node_newest="$t"
  done < <(git -C "$REPO" ls-files -m -o --exclude-standard -- node 2>/dev/null || true)
  if [ "$(stat -c %Y "$AGC_NODE")" -lt "$node_newest" ]; then
    echo "WARNING: $AGC_NODE is older than the newest change under node/ (a commit or an uncommitted edit) - rebuild (dual_aux.sh --build) unless that is what you want to test" >&2
  fi
fi
MONEROD_BIN="$(MONEROD="${MONEROD:-}" "$SCRIPTS/fetch_monerod.sh")"
TARI_BIN=""; TARI_SRC=""; TARI_JSON='null'
if [ "$WANT_TARI" = 1 ]; then
  TARI_BIN="$("$SCRIPTS/fetch_tari.sh")"; TARI_SRC="$("$SCRIPTS/fetch_tari.sh" --src)"; TARI_JSON="$("$SCRIPTS/fetch_tari.sh" --record)"
fi
DRIVER="$("$SCRIPTS/build_dual_aux_pool.sh")"

# ---- clean slate ------------------------------------------------------------------------------------------------
started=0
cleanup() { local rc=$?; if [ "$started" = 1 ] && { [ "$rc" -ne 0 ] || [ "$KEEP" = 0 ]; }; then stop_all; fi; }
trap cleanup EXIT
case "$D" in "$RUN"/dual_aux) ;; *) die "refusing to delete '$D'" ;; esac
rm -rf "$D"; mkdir -p "$D/logs" "$D/results" "$D/monerod"

# ---- monerod ----------------------------------------------------------------------------------------------------
cat >"$D/monerod.sh" <<EOF
#!/usr/bin/env bash
exec "$MONEROD_BIN" --regtest --fixed-difficulty 1 --offline --no-igd --data-dir "$D/monerod" \\
  --p2p-bind-ip 127.0.0.1 --p2p-bind-port $MP2P --rpc-bind-ip 127.0.0.1 --rpc-bind-port $MRPC \\
  --zmq-rpc-bind-port $MZMQ --non-interactive --log-level 1 --disable-rpc-ban
EOF
started=1
tmux new-session -d -s "$SESSION" -n monerod -x 220 -y 50 "exec bash $D/monerod.sh"
tmux pipe-pane -o -t "=$SESSION:=monerod" "cat >> $D/logs/monerod.pane.log"
monerod_up() { curl -sf -m 3 "http://127.0.0.1:$MRPC/json_rpc" -d '{"jsonrpc":"2.0","id":"0","method":"get_info"}' | jq -e '.result.height >= 1' >/dev/null; }
TIMEOUT=60 wait_for monerod_up || die "monerod did not come up (see $D/logs/monerod.pane.log)"
say "monerod $MONEROD_VERSION regtest up: rpc http://127.0.0.1:$MRPC, fixed difficulty 1"

# ---- one node, Tari's or AGC's: the same config recipe as up.sh (the mining variant of the presets) ----------------
# start_node NAME BINARY PRESETS P2P GRPC HTTP
start_node() {
  local name="$1" bin="$2" presets="$3" p2p="$4" grpc="$5" http="$6" cfg="$D/$1/localnet/config/config.toml" f
  mkdir -p "$(dirname "$cfg")"; : >"$cfg"
  for f in a_common b_peer_seeds c_base_node_a c_base_node_b_mining_allow_methods c_base_node_c d_console_wallet \
           f_merge_mining_proxy e_validator_node h_collectibles i_indexer j_dan_wallet_daemon; do
    cat "$presets/$f.toml" >>"$cfg"; echo >>"$cfg"
  done
  "$bin" -b "$D/$name" --network localnet --init --disable-splash-screen </dev/null >/dev/null 2>&1 || true
  {
    echo '#!/usr/bin/env bash'
    echo "# $name of the Story 4.2 dual-aux run; regenerated by dual_aux.sh. Never pipe this through tee: Ctrl-C would kill both."
    printf 'exec %q -b %q --network localnet --disable-splash-screen --grpc-enabled --grpc-address %q \\\n' \
      "$bin" "$D/$name" "/ip4/127.0.0.1/tcp/$grpc"
    printf '  -p %q -p %q -p %q -p %q -p %q \\\n' base_node.p2p.transport.type=tcp \
      "base_node.p2p.transport.tcp.listener_address=/ip4/127.0.0.1/tcp/$p2p" \
      "base_node.p2p.public_addresses=/ip4/127.0.0.1/tcp/$p2p" \
      base_node.p2p.allow_test_addresses=true base_node.use_libtor=false
    printf '  -p %q -p %q -p %q \\\n' "base_node.http_wallet_query_service.port=$http" \
      base_node.http_wallet_query_service.listen_ip=127.0.0.1 auto_update.check_interval=0
    # Errors as they are, not "Details are obscured": a rejection's reason is the evidence in the negative tests.
    printf '  -p %q \\\n' base_node.report_grpc_error=true
    echo '  "$@"'
  } >"$D/$name/start.sh"
  tmux new-window -d -t "$SESSION_T:" -n "$name" "exec bash $D/$name/start.sh"
  tmux pipe-pane -o -t "=$SESSION:=$name" "cat >> $D/logs/$name.pane.log"
}
# No seed peers on purpose: the two chains have different wire bytes (D-20) and must never talk to each other.
[ "$WANT_TARI" = 0 ] || start_node tari "$TARI_BIN" "$TARI_SRC/common/config/presets" "$TP2P" "$TGRPC" "$THTTP"
[ "$WANT_AGC" = 0 ] || start_node agc "$AGC_NODE" "$REPO/node/common/config/presets" "$AP2P" "$AGRPC" "$AHTTP"

# The pane's log first (pipe-pane keeps all of it; the scrollback keeps only tmux's history-limit lines), then the whole
# scrollback, into a variable: `capture-pane | grep -q` under pipefail can fail on a SIGPIPE when grep stops at the first match.
listening() {
  grep -aq 'State: Listening' "$D/logs/$1.pane.log" 2>/dev/null && return 0
  local pane; pane="$(tmux capture-pane -p -S - -t "=$SESSION:=$1")" || return 1; grep -q 'State: Listening' <<<"$pane"
}
wait_listening() {      # fail at once if the node's window is gone (it exited), not after the timeout
  local name="$1" t=0 windows
  until listening "$name"; do
    windows="$(tmux list-windows -t "$SESSION_T" -F '#{window_name}' || true)"
    grep -qx "$name" <<<"$windows" || die "$name exited before it was Listening (see $D/logs/$name.pane.log)"
    [ "$t" -lt 420 ] || die "$name never reached Listening (see $D/logs/$name.pane.log)"
    sleep 1; t=$((t + 1))
  done
}
say "waiting for the node(s) to reach the Listening state (a lone node waits out its 120 s DHT bootstrap timeout, docs/operations/private-testnet.md section 7)"
[ "$WANT_TARI" = 0 ] || wait_listening tari
[ "$WANT_AGC" = 0 ] || wait_listening agc
say "node(s) Listening"

# The driver's arguments: only the chains this run started.
ARGS=(--monerod "http://127.0.0.1:$MRPC" --xmr-addr "$XMR_ADDR" --out "$D/results/driver.json")
[ "$WANT_TARI" = 0 ] || ARGS+=(--tari-grpc "http://127.0.0.1:$TGRPC")
[ "$WANT_AGC" = 0 ] || ARGS+=(--agc-grpc "http://127.0.0.1:$AGRPC" --agc-address "${MINER_ADDRS[0]}")

if [ "$UP_ONLY" = 1 ]; then
  started=0      # the trap must not stop what the caller asked to keep
  echo "up: monerod http://127.0.0.1:$MRPC, Tari gRPC http://127.0.0.1:$TGRPC, AGC gRPC http://127.0.0.1:$AGRPC (tmux attach -r -t $SESSION; stop: tmux kill-session -t $SESSION_T)"
  echo "driver: $DRIVER ${ARGS[*]}"
  exit 0
fi

# ---- what this run is made of -----------------------------------------------------------------------------------
AGC_SHA=null; [ "$WANT_AGC" = 0 ] || AGC_SHA="\"$(sha256sum "$AGC_NODE" | cut -d' ' -f1)\""
BUILD_JSON="$(jq -n --arg head "$(git -C "$REPO" rev-parse HEAD 2>/dev/null || echo unknown)" \
  --argjson dirty "$(git -C "$REPO" status --porcelain 2>/dev/null | wc -l)" \
  --argjson agc "$AGC_SHA" --argjson tari "$TARI_JSON" \
  --arg monerod "$(sha256sum "$MONEROD_BIN" | cut -d' ' -f1)" --arg driver "$(sha256sum "$DRIVER" | cut -d' ' -f1)" \
  --arg driver_src "$(sha256sum "$REPO/testnet/tools/dual_aux_pool/src/main.rs" | cut -d' ' -f1)" \
  --arg script "$(sha256sum "$0" | cut -d' ' -f1)" \
  '{repo_head: $head, repo_uncommitted_files: $dirty, agc_node_sha256: $agc, tari: $tari, monerod_sha256: $monerod,
    dual_aux_pool_sha256: $driver, dual_aux_pool_source_sha256: $driver_src, dual_aux_sh_sha256: $script}')"

# ---- run the scenarios ------------------------------------------------------------------------------------------
say "running the scenarios ($DRIVER)"
set +e; "$DRIVER" "${ARGS[@]}" "${SCENARIOS[@]}" 2>&1 | tee "$D/logs/dual_aux_pool.log"; rc=${PIPESTATUS[0]}; set -e

# ---- independent cross-check: heights as each node's HTTP query service and monerod report them (the driver used gRPC) ----
# An endpoint that does not answer, or answers with something that is not a height, is a missing height (a FAIL below), never an abort with no verdict.
# D-114: the AGC node's probe is /get_agc_tip; the UNMODIFIED Tari v6.0.0 node is a different binary and keeps its own /get_tip_info.
http_height() { local h; if [ "$1" = "$AHTTP" ]; then h="$(curl -sf -m 5 "http://127.0.0.1:$1/get_agc_tip" | jq -r 'select(.has_tip) | .height' 2>/dev/null || true)"; else h="$(curl -sf -m 5 "http://127.0.0.1:$1/get_tip_info" | jq -r '.metadata.best_block_height' 2>/dev/null || true)"; fi; [[ "$h" =~ ^[0-9]+$ ]] && echo "$h" || true; }
monero_height() { local h; h="$(curl -sf -m 5 "http://127.0.0.1:$MRPC/json_rpc" -d '{"jsonrpc":"2.0","id":"0","method":"get_info"}' | jq '.result.height' 2>/dev/null || true)"; [[ "$h" =~ ^[0-9]+$ ]] && echo "$h" || echo null; }
HEIGHTS="$(jq -n --arg tari "$([ "$WANT_TARI" = 0 ] || http_height "$THTTP")" --arg agc "$([ "$WANT_AGC" = 0 ] || http_height "$AHTTP")" \
  --argjson monero "$(monero_height)" \
  '{tari_http: (if $tari == "" then null else ($tari|tonumber) end), agc_http: (if $agc == "" then null else ($agc|tonumber) end), monerod_height: $monero}')"
verdict=PASS
[ "$rc" = 0 ] || verdict=FAIL
if [ -f "$D/results/driver.json" ]; then
  # Every block a node accepted is one height (genesis is 0), so the two counts must agree, per chain.
  for chain in tari agc; do
    exp="$(jq -r --arg c "$chain" '.accepted[$c] // empty' "$D/results/driver.json")"; got="$(jq -r --arg c "${chain}_http" '.[$c] // empty' <<<"$HEIGHTS")"
    if [ -n "$exp" ] && [ "$exp" != "$got" ]; then echo "FAIL: $chain accepted $exp blocks by the driver's count but its HTTP query service says height ${got:-?}" >&2; verdict=FAIL; fi
  done
  mo_exp="$(jq -r '.accepted.monero // empty' "$D/results/driver.json")"; mo_got="$(jq -r '.monerod_height' <<<"$HEIGHTS")"
  if [ -n "$mo_exp" ] && [ "$((mo_exp + 1))" != "$mo_got" ]; then echo "FAIL: monerod accepted $mo_exp blocks, its height is $mo_got (a regtest chain starts at 1)" >&2; verdict=FAIL; fi
else
  verdict=FAIL
fi
stamp="$(date +%Y%m%dT%H%M%S)"; mkdir -p "$REPO/testnet/results/story-4-2"
out="$REPO/testnet/results/story-4-2/dual_aux-$stamp.json"
jq -n --arg verdict "$verdict" --arg when "$stamp" --argjson build "$BUILD_JSON" --argjson heights "$HEIGHTS" \
  --slurpfile driver "$D/results/driver.json" --arg cmd "$CMDLINE" \
  '{verdict: $verdict, at: $when, command: $cmd, chains: ($driver[0].unique_ids | keys), build: $build, heights: $heights, driver: $driver[0]}' >"$out" 2>/dev/null \
  || jq -n --arg verdict FAIL --arg when "$stamp" --arg cmd "$CMDLINE" --argjson build "$BUILD_JSON" '{verdict: $verdict, at: $when, command: $cmd, build: $build, driver: null}' >"$out"
echo
echo "$verdict: dual_aux  (result: ${out#$REPO/}; logs and node state: $D)"
[ "$KEEP" = 0 ] || echo "still running: tmux attach -r -t $SESSION      stop: tmux kill-session -t $SESSION_T"
[ "$verdict" = PASS ]
