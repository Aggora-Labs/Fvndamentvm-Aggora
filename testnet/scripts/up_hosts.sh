#!/usr/bin/env bash
# Story 4.8 T2: the two-host half of up.sh. SOURCED by up.sh when `--host-plan FILE` is given; never run directly, and never read when the
# option is absent (without it up.sh behaves exactly as before: testnet/scripts/test_up_hostplan.py compares it with a golden record).
#
# The plan is hostplan.py's JSON (read its header). up.sh runs on the LOCAL host (the one the plan marks `local`), which also holds monerod; it
# starts that host's nodes and, over ssh, the other hosts' nodes by running THIS SAME script there with `--host-part NAME --phase init|start|info`
# (the clone on the other host must be at the same commit and have its binaries built; `--build` builds on every host).
#   phase init   make each node's config and identity, write $RUN/ids-NAME.json                     (public keys only)
#   phase start  start the shaper and the nodes of host NAME, reading every node's key from $RUN/pks.json
#   phase info   print this clone's commit and agc_node sha256 as JSON
# Each node's p2p listener is on 127.0.0.1 (B+100+10i+3) behind a link_shaper process on the host's LAN address (B+100+10i), which is the node's
# public address; gRPC and HTTP stay on 127.0.0.1. Only p2p crosses the LAN.
# shellcheck shell=bash disable=SC2154

[ -n "${HOST_PLAN:-}" ] || die "up_hosts.sh is sourced by up.sh --host-plan, never run on its own"
for tool in tmux python3 jq curl ss git sha256sum ssh awk stat realpath; do command -v "$tool" >/dev/null || die "$tool is required"; done
DERIVED="$(python3 "$SCRIPTS/hostplan.py" derive "$HOST_PLAN")" || exit 1     # it names the fault itself
hp() { jq -r "$1" <<<"$DERIVED"; }
PLAN_NODES="$(hp .nodes)"
[ "${NODES_GIVEN:-0}" = 0 ] || [ "$NODES" = "$PLAN_NODES" ] || die "--nodes $NODES, but the plan names $PLAN_NODES nodes: the plan decides"
NODES="$PLAN_NODES"
PROFILE="$(hp .profile)"
MONEROD_HOST="$(hp .monerod_host)"
MONEROD_BASE="$(hp .monerod_base)"
if [ -n "$HOST_PART" ]; then ME="$HOST_PART"; else ME="$(hp .local_host)"; fi
[ "$(hp "[.hosts[]|select(.name==\"$ME\")]|length")" = 1 ] || die "host '$ME' is not in the plan"
[ "$BASE" = "$BASE_PORT_DEFAULT" ] || die "--base-port is the plan's: set base_port on each host in $HOST_PLAN"

run_real="$(realpath -m -- "${RUN:-/}")"; home_real="$(realpath -m -- "$HOME")"; repo_real="$(realpath -m -- "$REPO")"
case "$run_real" in /|"$home_real"|"$repo_real") die "refusing to use '$RUN' as the state directory: up.sh deletes node* and logs under it" ;; esac
case "$repo_real/" in "$run_real"/*) die "refusing to use '$RUN' as the state directory: it contains the repo" ;; esac
[[ "$RUN$REPO" =~ ^[A-Za-z0-9_./+@%:,-]+$ ]] || die "the state directory '$RUN' or the repo path '$REPO' has a character that needs quoting: use a plain path"

if [ -z "$MINERS" ]; then
  h=$((NODES / 2)); MINERS="0,$((h > 2 ? h - 2 : 1)),$h,$((NODES > h + 2 ? NODES - 2 : NODES - 1))"
  [ "$NODES" -ge 2 ] || MINERS=0
fi
IFS=, read -r -a RAW_MINERS <<<"$MINERS"
MINER_LIST=()
for m in "${RAW_MINERS[@]}"; do
  [[ "$m" =~ ^[0-9]+$ ]] && [ "$((10#$m))" -lt "$NODES" ] || die "miner '$m' is not a node index (0..$((NODES - 1)))"
  MINER_LIST+=("$((10#$m))")
done
mapfile -t MINER_LIST < <(printf '%s\n' "${MINER_LIST[@]}" | sort -nu)
MINERS="$(IFS=,; echo "${MINER_LIST[*]}")"
PRUNE_LIST=()
if [ -n "$PRUNE" ]; then
  IFS=, read -r -a RAW_PRUNE <<<"$PRUNE"
  for m in "${RAW_PRUNE[@]}"; do
    [[ "$m" =~ ^[0-9]+$ ]] && [ "$((10#$m))" -lt "$NODES" ] || die "--prune '$m' is not a node index (0..$((NODES - 1)))"
    PRUNE_LIST+=("$((10#$m))")
  done
fi
is_pruned() { local m; for m in "${PRUNE_LIST[@]}"; do [ "$m" = "$1" ] && return 0; done; return 1; }

host_nodes() { jq -r --arg h "$1" '.node[]|select(.host==$h)|.i' <<<"$DERIVED"; }
host_f() { jq -r --arg h "$1" --arg f "$2" '.hosts[]|select(.name==$h)|.[$f] // empty' <<<"$DERIVED"; }
node_f() { jq -r ".node[$1].$2" <<<"$DERIVED"; }
remote_hosts() { jq -r '.hosts[]|select(.local|not)|.name' <<<"$DERIVED"; }

# `ssh` to a plan host, a command line already shell-quoted by the caller. BatchMode: a password prompt is a failed leg, never a hang.
remote() { local h="$1"; shift; ssh -o BatchMode=yes -o ConnectTimeout=10 "$(host_f "$h" ssh)" "$@"; }
# The clone's own up.sh on host $1, one phase. Its state directory is that host's `run`.
remote_part() {
  local h="$1" phase="$2"; shift 2
  local repo run; repo="$(host_f "$h" repo)"; run="$(host_f "$h" run)"
  remote "$h" "cd $(printf %q "$repo") && AGC_TESTNET_RUN=$(printf %q "$run") AGC_TESTNET_SESSION=$(printf %q "$SESSION") ${AGC_LOCALNET_WIDTH_PRESET:+AGC_LOCALNET_WIDTH_PRESET=$(printf %q "$AGC_LOCALNET_WIDTH_PRESET")} ${AGC_LOCALNET_ONE_MESSAGE_LIMIT:+AGC_LOCALNET_ONE_MESSAGE_LIMIT=$(printf %q "$AGC_LOCALNET_ONE_MESSAGE_LIMIT")} ${AGC_LOCALNET_PIECE_BYTES:+AGC_LOCALNET_PIECE_BYTES=$(printf %q "$AGC_LOCALNET_PIECE_BYTES")} AGC_SLEEP_INHIBITED=1 testnet/scripts/up.sh --host-plan $(printf %q "$run/hostplan.json") --host-part $(printf %q "$h") --phase $phase ${PRUNE:+--prune $PRUNE} $* "
}

make_config() {
  local out="$1" presets="$REPO/node/common/config/presets"; mkdir -p "$(dirname "$out")"; : >"$out"
  for f in a_common b_peer_seeds c_base_node_a c_base_node_b_mining_allow_methods c_base_node_c d_console_wallet \
           f_merge_mining_proxy e_validator_node h_collectibles i_indexer j_dan_wallet_daemon; do
    cat "$presets/$f.toml" >>"$out"; echo >>"$out"
  done
  # Story 16.31 (L6): the harness reads the drop counters from the health route, which an operator's preset leaves off.
  sed -i 's/^grpc_server_allow_methods = \[/&\n    "get_agc_chain_health",/' "$out"
}
port_busy() { [ -n "$(ss -ltnH "( sport = :$1 )" 2>/dev/null)" ]; }

build_here() {
  say "building agc_node and agc_miner on $ME"
  local signer_flags="--features localnet-foundation-signer"
  [ -z "${AGC_NO_FOUNDATION_SIGNER:-}" ] || signer_flags=""
  (cd "$REPO/node" && env $(cargo_env) cargo build --release --locked ${AGC_CARGO_FLAGS:-} $signer_flags -p agc_node --bins)
}

# ---- phases ------------------------------------------------------------------------------------------------
phase_info() {
  jq -n --arg host "$ME" --arg head "$(git -C "$REPO" rev-parse HEAD 2>/dev/null || echo unknown)" \
    --arg sha "$( [ -x "$AGC_NODE" ] && sha256sum "$AGC_NODE" | cut -d' ' -f1 || echo missing)" \
    --argjson dirty "$(git -C "$REPO" status --porcelain -- node 2>/dev/null | wc -l)" \
    '{host: $host, repo_head: $head, agc_node_sha256: $sha, node_tree_uncommitted_files: $dirty}'
}

phase_init() {
  [ "$BUILD" = 0 ] || build_here
  [ -x "$AGC_NODE" ] && [ -x "$AGC_MINER" ] || die "missing $AGC_NODE or $AGC_MINER on host $ME. Build them there, or pass --build"
  "$SCRIPTS/down.sh" --quiet || true
  mkdir -p "$RUN"
  rm -rf "$RUN/logs" "$RUN"/node* "$RUN"/ids-*.json "$RUN"/pks.json "$RUN"/shaper*.json
  mkdir -p "$RUN/logs" "$RUN/results"
  local ids='{}' i idf pk
  for i in $(host_nodes "$ME"); do
    make_config "$RUN/node$i/localnet/config/config.toml"
    "$AGC_NODE" -b "$RUN/node$i" --network localnet --init --disable-splash-screen </dev/null >/dev/null 2>&1 || true
    idf="$RUN/node$i/localnet/config/base_node_id.json"
    [ -f "$idf" ] || die "host $ME: agc_node --init did not create $idf"
    pk="$(sed '/^\/\//d' "$idf" | jq -r .public_key)"
    [[ "$pk" =~ ^[0-9a-f]{64}$ ]] || die "host $ME node $i: $idf has no usable public_key ('$pk')"
    ids="$(jq -c --arg i "$i" --arg pk "$pk" '. + {($i): $pk}' <<<"$ids")"
  done
  echo "$ids" >"$RUN/ids-$ME.json"
}

phase_start() {
  [ -f "$RUN/pks.json" ] || die "host $ME: $RUN/pks.json is missing (phase init, then the coordinator gathers every key)"
  local i port
  for i in $(host_nodes "$ME"); do
    for port in "$(node_f "$i" p2p)" "$(node_f "$i" grpc)" "$(node_f "$i" http_port)" "$(node_f "$i" real_p2p)"; do
      port_busy "$port" && die "host $ME: port $port is in use (node $i of the plan)"
    done
  done
  local seed0; seed0="$(jq -r '."0"' "$RUN/pks.json")::$(node_f 0 public)"
  mkdir -p "$RUN/logs"
  # the shaper launcher: one process fronting every node of this host
  {
    echo '#!/usr/bin/env bash'
    echo "# the link shaper of host $ME (profile $PROFILE), regenerated by up.sh --host-plan"
    printf 'exec python3 %q --profile %q --stats %q \\\n' "$SCRIPTS/link_shaper.py" "$PROFILE" "$RUN/shaper-$ME.json"
    for i in $(host_nodes "$ME"); do
      printf '  --front %q \\\n' "$(host_f "$ME" lan):$(node_f "$i" p2p)=127.0.0.1:$(node_f "$i" real_p2p)"
    done
    echo '  "$@"'
  } >"$RUN/shaper.sh"
  for i in $(host_nodes "$ME"); do
    local seeds=""
    [ "$i" = 0 ] || seeds="$seed0"
    {
      echo '#!/usr/bin/env bash'
      echo "# node $i of the Story 4.8 two-host network (host $ME); regenerated by up.sh --host-plan. Never pipe this through tee."
      # Story 4.8 T7: the width preset is armed only by this variable (and the feature in the binary); carry it into the node's own shell.
      [ -z "${AGC_LOCALNET_WIDTH_PRESET:-}" ] || printf 'export AGC_LOCALNET_WIDTH_PRESET=%q\n' "$AGC_LOCALNET_WIDTH_PRESET"
      # Story 4.8 (D-826 §1 (i)): the scaled sync message, likewise armed only by its variable (and the feature in the binary).
      [ -z "${AGC_LOCALNET_ONE_MESSAGE_LIMIT:-}" ] || printf 'export AGC_LOCALNET_ONE_MESSAGE_LIMIT=%q\n' "$AGC_LOCALNET_ONE_MESSAGE_LIMIT"
      [ -z "${AGC_LOCALNET_ONE_MESSAGE_LIMIT:-}" ] || [ -z "${AGC_LOCALNET_PIECE_BYTES:-}" ] || printf 'export AGC_LOCALNET_PIECE_BYTES=%q\n' "$AGC_LOCALNET_PIECE_BYTES"
      printf 'exec %q -b %q --network localnet --disable-splash-screen --grpc-enabled --grpc-address %q \\\n' \
        "$AGC_NODE" "$RUN/node$i" "/ip4/127.0.0.1/tcp/$(node_f "$i" grpc)"
      printf '  -p %q -p %q -p %q -p %q -p %q \\\n' base_node.p2p.transport.type=tcp \
        "base_node.p2p.transport.tcp.listener_address=$(node_f "$i" listen)" \
        "base_node.p2p.public_addresses=$(node_f "$i" public)" \
        base_node.p2p.allow_test_addresses=true base_node.use_libtor=false
      printf '  -p %q -p %q -p %q \\\n' "base_node.http_wallet_query_service.port=$(node_f "$i" http_port)" \
        base_node.http_wallet_query_service.listen_ip=127.0.0.1 auto_update.check_interval=0
      if [ -n "$seeds" ]; then printf '  -p %q \\\n' "localnet.p2p.seeds.peer_seeds=$seeds"; fi
      if is_pruned "$i"; then echo '  --prune-proofs \'; fi
      echo '  "$@"'
    } >"$RUN/node$i/start.sh"
  done
  # tmux: window "shaper" first (it creates the session), monerod on its host, then the nodes
  tmux new-session -d -s "$SESSION" -n shaper -x 220 -y 50 "exec bash $RUN/shaper.sh"
  tmux pipe-pane -o -t "$(wtarget shaper)" "cat >> $RUN/logs/shaper.pane.log"
  shaper_up() { [ "$(jq -r .state "$RUN/shaper-$ME.json" 2>/dev/null)" = running ]; }
  TIMEOUT=30 wait_for shaper_up || die "the shaper on host $ME did not start (see $RUN/logs/shaper.pane.log)"
  if [ "$ME" = "$MONEROD_HOST" ]; then
    mkdir -p "$RUN/monerod"
    cat >"$RUN/monerod.sh" <<EOM
#!/usr/bin/env bash
exec "$MONEROD_BIN" --regtest --fixed-difficulty 1 --offline --no-igd --data-dir "$RUN/monerod" \\
  --p2p-bind-ip 127.0.0.1 --p2p-bind-port $MONEROD_BASE --rpc-bind-ip 127.0.0.1 --rpc-bind-port $((MONEROD_BASE + 1)) \\
  --zmq-rpc-bind-port $((MONEROD_BASE + 2)) --non-interactive --log-level 1 --disable-rpc-ban
EOM
    tmux new-window -d -t "$SESSION_T:" -n monerod "exec bash $RUN/monerod.sh"
    tmux pipe-pane -o -t "$(wtarget monerod)" "cat >> $RUN/logs/monerod.pane.log"
    monerod_up() { curl -sf -m 3 "http://127.0.0.1:$((MONEROD_BASE + 1))/json_rpc" -d '{"jsonrpc":"2.0","id":"0","method":"get_info"}' | jq -e '.result.height >= 1' >/dev/null; }
    TIMEOUT=60 wait_for monerod_up || die "monerod did not come up (see $RUN/logs/monerod.pane.log)"
    say "monerod $MONEROD_VERSION regtest up on $ME: rpc http://127.0.0.1:$((MONEROD_BASE + 1))"
  fi
  for i in $(host_nodes "$ME"); do
    tmux new-window -d -t "$SESSION_T:" -n "node$i" "exec bash $RUN/node$i/start.sh"
    tmux pipe-pane -o -t "$(wtarget "node$i")" "cat >> $RUN/logs/node$i.pane.log"
    http_up() { local b; b="$(curl -sf -m 2 "http://127.0.0.1:$(node_f "$1" http_port)/get_agc_tip")" && grep -q '"health"' <<<"$b"; }
    TIMEOUT=60 wait_for http_up "$i" || die "node $i on host $ME did not open its HTTP port (see $RUN/logs/node$i.pane.log)"
  done
  listening() { tmux capture-pane -p -t "$(wtarget "node$1")" | grep -q 'State: Listening'; }
  for i in $(host_nodes "$ME"); do
    TIMEOUT=420 wait_for listening "$i" || die "node $i on host $ME never reached Listening (see $RUN/logs/node$i.pane.log)"
  done
  say "host $ME: shaper (profile $PROFILE) and nodes $(host_nodes "$ME" | tr '\n' ' ')are Listening"
}

# ---- run ---------------------------------------------------------------------------------------------------
if [ -n "$HOST_PART" ]; then
  case "$HOST_PHASE" in
    info) phase_info ;;
    init) phase_init ;;
    start) phase_start ;;
    *) die "--host-part needs --phase info|init|start" ;;
  esac
  exit 0
fi

# the coordinator, on the local host ------------------------------------------------------------------------
[ "$ME" = "$MONEROD_HOST" ] || die "internal: the coordinator is not the monerod host"
[ "$(host_f "$ME" local)" = true ] || die "internal: $ME is not the local host of the plan"
started=0
remote_down() { local h; for h in $(remote_hosts); do remote "$h" "cd $(printf %q "$(host_f "$h" repo)") && AGC_TESTNET_RUN=$(printf %q "$(host_f "$h" run)") AGC_TESTNET_SESSION=$(printf %q "$SESSION") testnet/scripts/down.sh --quiet" || true; done; }
cleanup() {
  local rc=$?
  if [ "$rc" -ne 0 ] && [ "$started" = 1 ]; then
    echo "up.sh --host-plan failed (exit $rc): stopping the half-started network on every host (state and logs stay under each run directory)" >&2
    "$SCRIPTS/down.sh" --quiet || true
    remote_down
  fi
}
trap cleanup EXIT

MONEROD_BIN="$(MONEROD="${MONEROD:-}" "$SCRIPTS/fetch_monerod.sh")"
mkdir -p "$RUN"
started=1
"$SCRIPTS/down.sh" --quiet || true                      # stops a network that is already up here (and, through hostplan.json, on the others)
rm -rf "$RUN/monerod" "$RUN/testnet.json" "$RUN/logs"
mkdir -p "$RUN/logs" "$RUN/results"
cp "$HOST_PLAN" "$RUN/hostplan.json"
: >"$RUN/hostplan.coordinator"                          # only the host up.sh ran on carries this: down.sh then stops the other hosts too
INFO_LOCAL="$(phase_info)"
INFO_ALL="[$INFO_LOCAL"
for h in $(remote_hosts); do
  repo="$(host_f "$h" repo)"; run="$(host_f "$h" run)"
  remote "$h" "mkdir -p $(printf %q "$run")" || die "cannot reach host $h over ssh (BatchMode): is \`ssh $(host_f "$h" ssh)\` set up with a key?"
  remote "$h" "cat > $(printf %q "$run/hostplan.json")" <"$HOST_PLAN" || die "cannot copy the plan to host $h"
  # the same commit on every host, or the legs measure two different programs
  info="$(remote_part "$h" info)" || die "host $h: its clone did not answer (is $repo a clone with testnet/scripts/up.sh?)"
  jq -e . >/dev/null <<<"$info" || die "host $h: unreadable answer to phase info: $info"
  [ "$(jq -r .repo_head <<<"$info")" = "$(jq -r .repo_head <<<"$INFO_LOCAL")" ] \
    || die "host $h is at $(jq -r .repo_head <<<"$info") but this host is at $(jq -r .repo_head <<<"$INFO_LOCAL"): both hosts must run the same commit"
  INFO_ALL="$INFO_ALL,$info"
done
INFO_ALL="$INFO_ALL]"

build_flag=""; [ "$BUILD" != 1 ] || build_flag=--build
for h in $(remote_hosts); do
  say "initialising host $h"
  remote_part "$h" init $build_flag || die "host $h: phase init failed"
done
say "initialising host $ME"
phase_init
PKS="$(jq -c . "$RUN/ids-$ME.json")"
for h in $(remote_hosts); do
  PKS="$(jq -c -s '.[0] + .[1]' <(echo "$PKS") <(remote "$h" "cat $(printf %q "$(host_f "$h" run)/ids-$h.json")"))"
done
[ "$(jq 'length' <<<"$PKS")" = "$NODES" ] || die "gathered ${PKS:0:40}... public keys, expected $NODES"
echo "$PKS" >"$RUN/pks.json"
for h in $(remote_hosts); do
  remote "$h" "cat > $(printf %q "$(host_f "$h" run)/pks.json")" <<<"$PKS" || die "cannot copy the node keys to host $h"
done

# the host that holds node 0 starts first: every other node seeds from it
FIRST="$(node_f 0 host)"
order=("$FIRST"); for h in $(jq -r '.hosts[].name' <<<"$DERIVED"); do [ "$h" = "$FIRST" ] || order+=("$h"); done
for h in "${order[@]}"; do
  if [ "$h" = "$ME" ]; then phase_start
  else remote_part "$h" start || die "host $h: phase start failed"; fi
done

# ---- record the plan ---------------------------------------------------------------------------------------
{
  jq -n --arg session "$SESSION" --arg run "$RUN" --argjson nodes "$NODES" --argjson base "$MONEROD_BASE" --argjson miners "[$MINERS]" \
    --arg xmr "$XMR_ADDR" --arg mrpc "http://127.0.0.1:$((MONEROD_BASE + 1))" --arg mver "$MONEROD_VERSION" --arg mbin "$MONEROD_BIN" \
    --argjson plan "$DERIVED" --argjson pks "$PKS" --argjson builds "$INFO_ALL" --arg profile "$PROFILE" \
    '{session: $session, run_dir: $run, network: "localnet", nodes: $nodes, topology: "mesh", base_port: $base, miners: $miners, proxies: false,
      profile: $profile, build: {hosts: $builds}, xmr_addr: $xmr, monerod: {rpc: $mrpc, version: $mver, bin: $mbin}, plan: $plan,
      node: [$plan.node[] | . as $n | $plan.hosts[] | select(.name == $n.host) | . as $h |
             {i: $n.i, pk: $pks[($n.i|tostring)], window: ("node" + ($n.i|tostring)), host: $n.host, lan: $n.lan, p2p: $n.p2p, real_p2p: $n.real_p2p,
              grpc: $n.grpc, http: ("http://127.0.0.1:" + ($n.http_port|tostring)), proxy: null,
              dir: (($h.run // $run) + "/node" + ($n.i|tostring)), shaper_stats: (($h.run // $run) + "/shaper-" + $h.name + ".json")}]}'
} >"$RUN/testnet.json"

cat <<EOM

The two-host private network is up: $NODES agc_node (localnet) on $(jq -r '[.hosts[].name]|join(" + ")' <<<"$DERIVED"), link profile $PROFILE, monerod $MONEROD_VERSION regtest on $ME; miners named: $MINERS.
  A remote node's gRPC and HTTP are reached through ssh tunnels the harness (agcnet.Net) opens; only p2p crosses the LAN, behind link_shaper.
  clock offset:          python3 testnet/scripts/agcnet.py clock-offset
  stop:                  testnet/scripts/down.sh        (stops the other hosts too)
  state, logs, results:  $RUN
EOM
