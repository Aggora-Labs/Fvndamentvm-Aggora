#!/usr/bin/env bash
# Story 4.1: stand up the private AGC network on this machine (D-24): one monerod regtest chain and N
# agc_node processes on localhost with real p2p between them, mined by agc_miner (Story 2.6h).
# Every process runs in its own window of the tmux session "agc-testnet".
#
#   testnet/scripts/up.sh --nodes 10 --monero regtest
#
# options
#   --nodes N         AGC nodes (default 10; Story 4.1 needs >= 10; 1 is a development smoke run, Story 6.0 `mvp_end_to_end.sh --quick`)
#   --monero regtest  the only Monero network supported: a regtest monerod at fixed difficulty 1
#   --network NAME    localnet (default) or testnet (Story 26.8): TestNet's genesis, epoch, difficulty floor and real RandomX mining, on loopback; no
#                     LocalNet switch, key or test feature; each node talks to its pinned neighbours alone (docs/operations/private-testnet.md)
#   --seeds-not-pins  with --network testnet: the same neighbours, named as seeds and not as pinned peers, so that they can be banned (a node never bans
#                     a pinned peer). For a run that must cut the network in two; nodes may then also find each other.
#   --prune LIST      nodes that run with --prune-proofs (Story 6.4, D-224): they keep a proofless record of every block below their
#                     rewind floor and answer a request below it `not_found("pruned below F")`. Default none (every node an archive).
#                     The measurement run is `--prune 1,2,3,4,5,6,7,8,9`: one archive (node 0) and nine pruned nodes (docs/operations/private-testnet.md).
#   --miners LIST     nodes a script mines against with agc_miner, e.g. 0,3,5,8 (default: two in each half of the network)
#   --base-port P     first port of the plan in lib.sh (default 28100)
#   --build           cargo build --release agc_node (and agc_miner) first (needs the node/ toolchain, ~10 min cold)
#   --no-proxy        accepted and ignored (Story 2.6x, D-117): there is no proxy path any more. Tari's merge-mining proxy is typed
#                     on Tari's block and cannot mine the AGC note model, and it left the workspace; mine with agc_miner
#                     (testnet/scripts/agc_live.py). AGC_CARGO_FLAGS adds cargo flags to --build (the default
#                     build has no Tor and needs no autotools, D-853). Story 8.7d (D-206, DW-529): --build ALWAYS adds `--features
#                     localnet-foundation-signer` (the Foundation's genesis signer is a PUBLISHED, worthless key, honoured on LocalNet
#                     alone: any other network refuses to start); AGC_NO_FOUNDATION_SIGNER=1 leaves it out. Either way, up.sh says
#                     whether the binary it is about to start carries it. Story 16.7: AGC_FOUNDATION_MULTISIG=1 builds the 2-of-3 test set
#                     (`localnet-foundation-multisig`: three published, worthless keys at threshold 2) instead, for `agc_live.py authority-sign`.
#   --slow-node LIST  Story 16.32 (D-823): nodes that run the SLOW-NODE PROFILE Story 16.29 pinned: RandomX WITHOUT JIT (the node-local switch
#                     AGC_RANDOMX_NO_JIT=1: same hashes, slower; not a validity rule) and a CPU limit: one core by `taskset -c <last core>`, or, with
#                     AGC_SLOW_CPUQUOTA=<percent>, `systemd-run --user --scope -p CPUQuota=<percent>%`. Both are written into testnet.json ("slow_nodes")
#                     and into the node's start.sh. The slowdown factor is [ESTIMATE] until someone runs a real slow board. One host only.
#                     `AGC_LOCALNET_WIDTH_PRESET=1` (Story 4.8 T7; the binary needs the `localnet-width-preset` feature) is carried into every node's
#                     start.sh and recorded as "width_preset"; agc_live.py --scale production requires both.
#                     `AGC_LOCALNET_ONE_MESSAGE_LIMIT=<bytes>` (and optionally `AGC_LOCALNET_PIECE_BYTES=<bytes>`) (Story 4.8, D-826 §1 (i); the binary needs
#                     the `localnet-small-sync-message` feature) is carried into every node's start.sh the same way: the sync's "one message" is that many
#                     bytes on every node (D-826's L6: 1048576, the real 1 MiB piece); the `sync-pieces` leg uses 1100 and 512. Without it a feature build
#                     runs at the real limits.
#                     `AGC_LOCALNET_LIST7_HEIGHT=<H>` (Story 18.18, D-828, EA-11; the binary needs the `test-list7` feature: AGC_CARGO_FLAGS="--features test-list7") is carried
#                     into every node's start.sh the same way, so a node RESTARTED by a leg is still armed: the test-only seventh list activates at height H (header
#                     version 1). `testnet/scripts/list_activation_e2e.py` is the leg that uses it.
#                     `AGC_LOCALNET_FREE_DIFFICULTY=1` (Story 19.17a, D-834, DW-2191; the binary needs the `localnet-free-difficulty` feature:
#                     AGC_CARGO_FLAGS="--features localnet-free-difficulty" up.sh --build) is carried into every node's start.sh the same way and recorded as
#                     "free_difficulty": Story 19.13b's profile, whose RandomXM target is free to move from 1. It has its OWN genesis, so every node runs it or
#                     none does (a profile node and a default node refuse each other at the genesis hash). Any value but 1 is refused here, by name.
#   --force           go ahead even if free memory looks too small for N nodes
#   --host-plan FILE  Story 4.8: a TWO-HOST network from a JSON plan (testnet/scripts/hostplan.py describes it): each node's p2p sits behind a
#                     link_shaper.py process on its host's LAN address, the other host is driven over ssh, only p2p crosses the LAN. up_hosts.sh does it;
#                     without this option nothing below changes (test_up_hostplan.py). (--host-part and --phase are the internal ssh half.)
#   --mode MODE       loopback (the default, everything above) or addr (Story 20.7, D-834): each node in its OWN container with its own address, across
#                     five IPv4 /16 and three IPv6 /32 ranges, so the per-address limits run live (addr_net.py; docs/operations/private-testnet.md). Stop: down.sh --mode addr
# Watch it read-only:  tmux attach -r -t agc-testnet      Stop it:  testnet/scripts/down.sh
source "$(dirname "${BASH_SOURCE[0]}")/lib.sh"

inhibit_sleep "$@"
NODES=10 MONERO="" MINERS="" PRUNE="" BASE=$BASE_PORT_DEFAULT BUILD=0 FORCE=0 SEEDS_NOT_PINS=0
MODE=loopback     # Story 20.7: `--mode addr` hands over to addr_net.py before anything below runs; loopback is this file, unchanged
SLOW=""
NETWORK=localnet
HOST_PLAN="" HOST_PART="" HOST_PHASE="" NODES_GIVEN=0     # Story 4.8: all empty/0 unless --host-plan is given
while [ $# -gt 0 ]; do
  case "$1" in
    --nodes) NODES="$2"; NODES_GIVEN=1; shift 2 ;;
    --monero) MONERO="$2"; shift 2 ;;
    --network) [ $# -ge 2 ] || die "--network needs a value: localnet or testnet"; NETWORK="$2"; shift 2 ;;
    --seeds-not-pins) SEEDS_NOT_PINS=1; shift ;;
    --miners) MINERS="$2"; shift 2 ;;
    --prune) PRUNE="$2"; shift 2 ;;
    --base-port) BASE="$2"; shift 2 ;;
    --build) BUILD=1; shift ;;
    --force) FORCE=1; shift ;;
    --slow-node) SLOW="$2"; shift 2 ;;
    --host-plan) HOST_PLAN="$2"; shift 2 ;;
    --mode) [ $# -ge 2 ] || die "--mode needs a value: loopback or addr"; MODE="$2"; shift 2 ;;
    --host-part) HOST_PART="$2"; shift 2 ;;
    --phase) HOST_PHASE="$2"; shift 2 ;;
    --no-proxy) shift ;;     # a no-op since Story 2.6x: there is no proxy path
    -h|--help) sed -n '2,32p' "$0"; exit 0 ;;
    *) die "unknown option: $1" ;;
  esac
done
[ "$SEEDS_NOT_PINS" = 0 ] || [ "$NETWORK" = testnet ] || die "--seeds-not-pins goes with --network testnet: LocalNet pins no peer"
case "$NETWORK" in
  localnet) ;;
  testnet)     # Story 26.8: nothing of LocalNet reaches TestNet, and nothing outside this machine reaches these nodes
    [ "$MODE" = loopback ] && [ -z "$HOST_PLAN$HOST_PART$HOST_PHASE" ] || die "--network testnet runs on this machine's loopback only: --mode addr and --host-plan are LocalNet only"
    for v in $(compgen -e); do
      case "$v" in
        AGC_LOCALNET_*|AGC_FOUNDATION_MULTISIG) die "$v is set: it arms a LocalNet test switch or key; unset it for --network testnet" ;;
        TARI_*__*) die "$v is set: it overrides node configuration (it could name peers outside this machine); unset it for --network testnet" ;;
      esac
    done
    case "${AGC_CARGO_FLAGS:-}" in *localnet*|*test-list7*|*failpoints*) die "AGC_CARGO_FLAGS names a test-only feature: --network testnet builds the release features only" ;; esac ;;
  *) die "--network must be localnet or testnet, not '$NETWORK'" ;;
esac
case "$MODE" in
  loopback) ;;
  addr)     # Story 20.7: containers with real addresses; only --nodes (and --force) mean anything there, anything else is refused rather than ignored
    [ -z "$HOST_PLAN$HOST_PART$HOST_PHASE$SLOW$PRUNE$MONERO$MINERS" ] && [ "$BUILD" = 0 ] && [ "$BASE" = "$BASE_PORT_DEFAULT" ] \
      || die "--mode addr takes only --nodes and --force"
    # Story 19.17a: addr_net.py does not carry the free-difficulty profile, so asking for both is refused rather than silently ignored.
    [ -z "${AGC_LOCALNET_FREE_DIFFICULTY:-}" ] || die "AGC_LOCALNET_FREE_DIFFICULTY is for the loopback network: --mode addr does not carry it; unset it or drop --mode addr"
    exec python3 "$SCRIPTS/addr_net.py" up --nodes "$NODES" $([ "$FORCE" = 1 ] && echo --force) ;;
  *) die "--mode must be loopback or addr, not '$MODE'" ;;
esac
[ -z "$HOST_PLAN" ] || [ -z "$SLOW" ] || die "--slow-node is for the one-host network (Story 16.32 runs production mode on one host at a time)"
# Story 19.17a: the two-host path does not carry the free-difficulty profile, so asking for both is refused rather than silently ignored.
[ -z "$HOST_PLAN" ] || [ -z "${AGC_LOCALNET_FREE_DIFFICULTY:-}" ] || die "AGC_LOCALNET_FREE_DIFFICULTY is for the one-host network: --host-plan does not carry it to the other host (Story 19.17a arms the profile on one host only); unset it or drop --host-plan"
if [ -n "$HOST_PLAN" ]; then source "$SCRIPTS/up_hosts.sh"; exit 0; fi     # Story 4.8: the two-host path; the rest of this file is the one-host path, untouched
[ -z "$HOST_PART$HOST_PHASE" ] || die "--host-part and --phase belong to --host-plan"
[ "${MONERO:-regtest}" = regtest ] || die "--monero $MONERO: only 'regtest' is supported (Story 4.1 mines against a regtest chain)"
[[ "$NODES" =~ ^[0-9]+$ ]] && NODES=$((10#$NODES)) && [ "$NODES" -ge 1 ] || die "--nodes must be an integer >= 1"     # 10#: 010 is ten, not octal eight; Story 6.0: ONE node is the smoke run's (mvp_end_to_end.sh --quick)
[ "$NODES" -ge 10 ] || echo "WARNING: $NODES nodes is below Story 4.1's floor of 10 (fine for debugging, not for the acceptance run)" >&2
[ "$NETWORK" != testnet ] || [ "$NODES" -ge 2 ] || die "--network testnet needs at least 2 nodes: each node talks to the others alone"
[ "$NODES" -le 12 ] || die "at most 12 nodes: testnet/scripts/lib.sh carries 12 miner addresses"

[[ "$BASE" =~ ^[0-9]+$ ]] && BASE=$((10#$BASE)) && [ "$BASE" -ge 1024 ] && [ $((BASE + 103 + 10 * (NODES - 1))) -le 65535 ] \
  || die "--base-port must be an integer from 1024 to $((65535 - 103 - 10 * (NODES - 1))) for $NODES nodes"
# up.sh deletes node*, proxy* and logs under the state directory: never let that be the repo (node/ is the Tari fork), one of
# its parents, the home directory or /. Compared after resolving, so /tmp/../ or a trailing slash does not slip past.
run_real="$(realpath -m -- "${RUN:-/}")"; home_real="$(realpath -m -- "$HOME")"; repo_real="$(realpath -m -- "$REPO")"
case "$run_real" in /|"$home_real"|"$repo_real") die "refusing to use '$RUN' as the state directory: up.sh deletes node*, proxy* and logs under it" ;; esac
case "$repo_real/" in "$run_real"/*) die "refusing to use '$RUN' as the state directory: it contains the repo, and up.sh deletes node* under it" ;; esac
# The path goes into tmux shell commands and into testnet.json: refuse what would need quoting there.
[[ "$RUN$REPO" =~ ^[A-Za-z0-9_./+@%:,-]+$ ]] || die "the state directory '$RUN' or the repo path '$REPO' has a space, quote or other shell character: use a plain path (AGC_TESTNET_RUN)"

if [ -z "$MINERS" ]; then           # two miners in each half: nodes 0 and h-2 | h and N-2   (h = N/2)
  h=$((NODES / 2)); MINERS="0,$((h > 2 ? h - 2 : 1)),$h,$((NODES > h + 2 ? NODES - 2 : NODES - 1))"
  [ "$NODES" -ge 2 ] || MINERS=0     # one node: it is the only miner (the formula above would name a node 1 that does not exist)
  [ "$NETWORK" != testnet ] || MINERS=0     # Story 26.8: real work, so one miner
fi
IFS=, read -r -a RAW_MINERS <<<"$MINERS"
MINER_LIST=()
for m in "${RAW_MINERS[@]}"; do
  [[ "$m" =~ ^[0-9]+$ ]] && [ "$((10#$m))" -lt "$NODES" ] || die "miner '$m' is not a node index (0..$((NODES - 1)))"
  MINER_LIST+=("$((10#$m))")
done
mapfile -t MINER_LIST < <(printf '%s\n' "${MINER_LIST[@]}" | sort -nu)     # each node is named at most once
MINERS="$(IFS=,; echo "${MINER_LIST[*]}")"

# Story 6.4: which nodes prune (a list of node indices, like --miners).
PRUNE_LIST=()
if [ -n "$PRUNE" ]; then
  IFS=, read -r -a RAW_PRUNE <<<"$PRUNE"
  for m in "${RAW_PRUNE[@]}"; do
    [[ "$m" =~ ^[0-9]+$ ]] && [ "$((10#$m))" -lt "$NODES" ] || die "--prune '$m' is not a node index (0..$((NODES - 1)))"
    PRUNE_LIST+=("$((10#$m))")
  done
fi
# Story 16.32: which nodes run the slow-node profile (a list of node indices, like --prune).
SLOW_LIST=()
if [ -n "$SLOW" ]; then
  IFS=, read -r -a RAW_SLOW <<<"$SLOW"
  for m in "${RAW_SLOW[@]}"; do
    [[ "$m" =~ ^[0-9]+$ ]] && [ "$((10#$m))" -lt "$NODES" ] || die "--slow-node '$m' is not a node index (0..$((NODES - 1)))"
    SLOW_LIST+=("$((10#$m))")
  done
  mapfile -t SLOW_LIST < <(printf '%s\n' "${SLOW_LIST[@]}" | sort -nu)
  if [ -n "${AGC_SLOW_CPUQUOTA:-}" ]; then
    [[ "$AGC_SLOW_CPUQUOTA" =~ ^[0-9]+$ ]] && [ "$AGC_SLOW_CPUQUOTA" -ge 1 ] || die "AGC_SLOW_CPUQUOTA must be a percentage, e.g. 100"
    command -v systemd-run >/dev/null || die "AGC_SLOW_CPUQUOTA needs systemd-run; unset it to limit the node to one core with taskset"
    SLOW_LIMIT="systemd-run --user --scope -q -p CPUQuota=${AGC_SLOW_CPUQUOTA}%"; SLOW_LIMIT_DESC="CPUQuota=${AGC_SLOW_CPUQUOTA}% (systemd-run --user --scope)"
  else
    command -v taskset >/dev/null || die "--slow-node needs taskset (or AGC_SLOW_CPUQUOTA with systemd-run)"
    SLOW_CORE=$(( $(nproc) - 1 ))
    SLOW_LIMIT="taskset -c $SLOW_CORE"; SLOW_LIMIT_DESC="one core (taskset -c $SLOW_CORE)"
  fi
fi
is_slow() { local m; for m in "${SLOW_LIST[@]}"; do [ "$m" = "$1" ] && return 0; done; return 1; }
# Story 4.8 T7: the width preset is armed by this variable alone (and the feature in the binary); it is recorded, never assumed.
WIDTH_PRESET=0; case "${AGC_LOCALNET_WIDTH_PRESET:-}" in ""|0|false) ;; *) WIDTH_PRESET=1 ;; esac
# Story 4.8 (D-826 §1 (i)): the small sync message is armed by this variable alone (and the feature in the binary); carried, never assumed.
SMALL_SYNC=0; [ -z "${AGC_LOCALNET_ONE_MESSAGE_LIMIT:-}" ] || SMALL_SYNC=1
# Story 18.18 (D-828, EA-11): the test-only seventh list is armed by this variable alone (and the feature in the binary); carried, never assumed.
LIST7=0; [ -z "${AGC_LOCALNET_LIST7_HEIGHT:-}" ] || LIST7=1
# Story 19.17a (D-834, DW-2191): Story 19.13b's free-difficulty profile is armed by this variable alone (and the feature in the binary); carried, never assumed.
FREE_DIFF=0; [ -z "${AGC_LOCALNET_FREE_DIFFICULTY:-}" ] || FREE_DIFF=1
is_pruned() { local m; for m in "${PRUNE_LIST[@]}"; do [ "$m" = "$1" ] && return 0; done; return 1; }

# ---- preflight -------------------------------------------------------------------------------------------
for tool in tmux python3 jq curl ss git sha256sum bzip2 awk stat realpath; do command -v "$tool" >/dev/null || die "$tool is required"; done
python3 -c 'import sys; sys.exit(sys.version_info < (3, 9))' || die "python3 >= 3.9 is required"
if [ "$BUILD" = 1 ]; then
  say "building agc_node and agc_miner (this is slow on a cold target dir)"
  signer_flags="--features localnet-foundation-signer"
  [ -z "${AGC_NO_FOUNDATION_SIGNER:-}" ] || signer_flags=""
  [ "$NETWORK" != testnet ] || signer_flags=""     # Story 26.8: the published key is LocalNet's alone
  # Story 16.7: AGC_FOUNDATION_MULTISIG=1 builds the LocalNet 2-of-3 Foundation test set (three PUBLISHED, worthless keys, threshold 2; implies the feature above)
  # instead of the 1-of-1 key, so `agc_live.py authority-sign` can run the m-of-n rule in a ten-node block. Rebuild with plain --build afterwards for the 1-of-1 build.
  if [ -n "${AGC_FOUNDATION_MULTISIG:-}" ]; then
    [ -z "${AGC_NO_FOUNDATION_SIGNER:-}" ] || die "AGC_FOUNDATION_MULTISIG needs the Foundation signer feature, and AGC_NO_FOUNDATION_SIGNER leaves it out: pick one"
    signer_flags="--features localnet-foundation-multisig"
    say "AGC_FOUNDATION_MULTISIG: building the LocalNet 2-of-3 Foundation test set (published, worthless keys)"
  fi
  (cd "$REPO/node" && env $(cargo_env) cargo build --release --locked ${AGC_CARGO_FLAGS:-} $signer_flags -p agc_node --bins)
fi
[ -x "$AGC_NODE" ] && [ -x "$AGC_MINER" ] || die "missing $AGC_NODE or $AGC_MINER. Build them: (cd node && cargo build --release --locked -p agc_node --bins), or pass --build"
node_commit="$(git -C "$REPO" log -1 --format=%ct -- node 2>/dev/null || true)"; node_commit="${node_commit:-0}"     # empty: no commit touches node/
if [ "$(stat -c %Y "$AGC_NODE")" -lt "$node_commit" ]; then
  echo "WARNING: $AGC_NODE is older than the last commit touching node/ - rebuild (up.sh --build) unless that is what you want to test" >&2
fi
# Story 8.7d (D-206, DW-529): say whether the binary carries the LocalNet Foundation signer (its published seed is in the binary iff the
# feature was on: that is the property the release-binary grep in CI checks from the other side).
if [ "$NETWORK" = testnet ]; then
  # Story 26.8: a binary that carries a published key or a test switch is refused, whatever built it.
  for marker in "$FOUNDATION_SEED" "$FOUNDATION_SEED_2" "$FOUNDATION_SEED_3" "$FOUNDATION_SLH_LABEL" "$CHECKPOINT_SEED" "$CHECKPOINT_SLH_LABEL" \
                "$SMALL_SYNC_MARKER" "$WIDTH_PRESET_MARKER" "$TEST_LIST7_MARKER" "$FREE_DIFFICULTY_MARKER" "$LYING_NODE_MARKER"; do
    for bin in "$AGC_NODE" "$AGC_MINER"; do
      ! grep -qaF -- "$marker" "$bin" || die "$bin carries a LocalNet test feature or published key ($marker): --network testnet takes a release build only (up.sh --network testnet --build)"
    done
  done
  FOUNDATION_SIGNER=off
  say "network: testnet (its own genesis, epoch and difficulty floor; real RandomX work; no LocalNet key or test feature in the binaries)"
  say "no award, cancellation, Foundation payment, term decision, re-key or founder checkpoint can be signed here before Story 26.7 (the real TestNet keys are placeholders)"
elif grep -qa "$FOUNDATION_SEED" "$AGC_NODE"; then
  FOUNDATION_SIGNER=on
  say "localnet-foundation-signer: ON in $AGC_NODE (the Foundation's genesis signer is a PUBLISHED, worthless key; it is honoured on LocalNet alone, and the \`foundation-signer\` leg of agc_live.py checks that --network testnet refuses)"
  # Story 16.7: which set the binary carries (the extra seeds are in it iff localnet-foundation-multisig was on).
  if grep -qa "$FOUNDATION_SEED_2" "$AGC_NODE" && grep -qa "$FOUNDATION_SEED_3" "$AGC_NODE"; then
    FOUNDATION_SIGNER=on-multisig
    say "localnet-foundation-multisig: ON in $AGC_NODE (the Foundation's genesis set is 2-of-3 over THREE published, worthless keys; rebuild with plain up.sh --build for the 1-of-1 build)"
  else
    say "localnet-foundation-multisig: OFF in $AGC_NODE (the Foundation's genesis set is the 1-of-1 published key; AGC_FOUNDATION_MULTISIG=1 up.sh --build for the 2-of-3 set)"
  fi
else
  FOUNDATION_SIGNER=off
  say "localnet-foundation-signer: OFF in $AGC_NODE (no Foundation payment can be signed on this network; build with up.sh --build for the feature)"
fi
# Story 16.32: the width preset asked for, the binary must carry it (a feature build; the marker string is in it iff it does).
WIDTH_PRESET_BINARY=off; grep -qa "$WIDTH_PRESET_MARKER" "$AGC_NODE" && WIDTH_PRESET_BINARY=on
if [ "$WIDTH_PRESET" = 1 ] && [ "$WIDTH_PRESET_BINARY" != on ]; then
  die "AGC_LOCALNET_WIDTH_PRESET is set but $AGC_NODE was built without the localnet-width-preset feature (build: cargo build --release -p agc_node --bins --features localnet-width-preset)"
fi
[ "$WIDTH_PRESET" = 0 ] || say "width preset: ON (LocalNet only; every figure from this network is a prefilled chain: transport and verify only, the width rule is not exercised)"
# Story 4.8 (D-826 §1 (i)): the scaled sync message asked for, the binary must carry the feature (the marker string is in it iff it does).
if [ "$SMALL_SYNC" = 1 ] && ! grep -qa "$SMALL_SYNC_MARKER" "$AGC_NODE"; then
  die "AGC_LOCALNET_ONE_MESSAGE_LIMIT is set but $AGC_NODE was built without the localnet-small-sync-message feature (build: cargo build --release -p agc_node --bins --features localnet-small-sync-message)"
fi
# Story 18.18: the same for the test-only seventh list (the marker string is in the binary iff the `test-list7` feature was on).
if [ "$LIST7" = 1 ] && ! grep -qa "$TEST_LIST7_MARKER" "$AGC_NODE"; then
  die "AGC_LOCALNET_LIST7_HEIGHT is set but $AGC_NODE was built without the test-list7 feature (build: AGC_CARGO_FLAGS=\"--features test-list7\" up.sh --build, or cargo build --release -p agc_node --bins --features test-list7)"
fi
# Story 19.17a (DW-2191): the same for the free-difficulty profile (the marker string is in the binary iff the `localnet-free-difficulty` feature was on).
# The node refuses a value other than 1 at its start gate (Story 19.13b); the script refuses it first, so the failure is here and names the variable.
if [ "$FREE_DIFF" = 1 ]; then
  [ "$AGC_LOCALNET_FREE_DIFFICULTY" = 1 ] || die "AGC_LOCALNET_FREE_DIFFICULTY is '$AGC_LOCALNET_FREE_DIFFICULTY': the one value it takes is 1 (unset it for the default LocalNet)"
  grep -qa "$FREE_DIFFICULTY_MARKER" "$AGC_NODE" || die "AGC_LOCALNET_FREE_DIFFICULTY is set but $AGC_NODE was built without the localnet-free-difficulty feature (build: AGC_CARGO_FLAGS=\"--features localnet-free-difficulty\" up.sh --build, or cargo build --release -p agc_node --bins --features localnet-free-difficulty)"
  say "free-difficulty profile: ARMED (LocalNet only; the RandomXM target is free to move from 1, and the profile has its OWN genesis, so every node needs it: a profile node and a default node refuse each other at the genesis hash)"
fi
[ "$LIST7" = 0 ] || say "test-only seventh list: ARMED to activate at height $AGC_LOCALNET_LIST7_HEIGHT (LocalNet only; header version 1 from that height; a release binary carries none of it)"
[ "$SMALL_SYNC" = 0 ] || say "small sync message: ON (LocalNet only; one message is $AGC_LOCALNET_ONE_MESSAGE_LIMIT bytes, a piece ${AGC_LOCALNET_PIECE_BYTES:-the real 1 MiB}; the push gate keeps the real frame; label figures [MEASURED, frame scaled])"
MONEROD_BIN="$(MONEROD="${MONEROD:-}" "$SCRIPTS/fetch_monerod.sh")"
# What every result of this network was produced with (recorded in testnet.json, and by report.sh in its result).
BUILD_JSON="$(jq -n --arg head "$(git -C "$REPO" rev-parse HEAD 2>/dev/null || echo unknown)" \
  --arg node_commit "$(git -C "$REPO" log -1 --format=%H -- node 2>/dev/null || echo unknown)" \
  --argjson dirty "$(git -C "$REPO" status --porcelain -- node 2>/dev/null | wc -l)" \
  --arg agc_node "$(sha256sum "$AGC_NODE" | cut -d' ' -f1)" \
  --arg monerod "$(sha256sum "$MONEROD_BIN" | cut -d' ' -f1)" --arg agc_node_bin "$AGC_NODE" --arg foundation_signer "$FOUNDATION_SIGNER" \
  '{repo_head: $head, node_tree_last_commit: $node_commit, node_tree_uncommitted_files: $dirty,
    agc_node_bin: $agc_node_bin, agc_node_sha256: $agc_node, monerod_sha256: $monerod, localnet_foundation_signer: $foundation_signer}')"

# ---- clean slate -----------------------------------------------------------------------------------------
# Stop a network that is already up first: its own processes count against the memory check below.
"$SCRIPTS/down.sh" --quiet || true
avail_mb=$(awk '/MemAvailable/ {print int($2 / 1024)}' "${AGC_MEMINFO:-/proc/meminfo}")     # AGC_MEMINFO: a test's own figure
need_mb=$((NODES * 420 + 700))     # measured: ~310 MB an agc_node once it has validated a block, ~280 MB monerod
# Story 16.32: with the width preset a block is up to ~18 MB, held in each node's pool, kept store and sync buffers: [ESTIMATE] 400 MB more a node until
# the production runs record the peak (testnet/results/story-16-32/). AGC_PRESET_EXTRA_MB overrides it.
[[ "${AGC_PRESET_EXTRA_MB:-400}" =~ ^[0-9]+$ ]] || die "AGC_PRESET_EXTRA_MB must be a whole number of MB"
[ "$WIDTH_PRESET" = 0 ] || need_mb=$((need_mb + NODES * ${AGC_PRESET_EXTRA_MB:-400}))
if [ "$NETWORK" = testnet ]; then     # Story 26.8: the miner hashes; its fast mode is counted when it fits, else its light mode
  fast_mb="$(python3 "$SCRIPTS/netcfg.py" fast-mib)"
  if [ "$avail_mb" -ge $((need_mb + fast_mb)) ]; then
    need_mb=$((need_mb + fast_mb))
    say "memory: ~$need_mb MB for $NODES nodes and the miner in FAST mode ($fast_mb MB of it the miner's); $avail_mb MB available"
  else
    need_mb=$((need_mb + 400))
    say "memory: ~$need_mb MB for $NODES nodes and the miner in LIGHT mode, several times slower (fast mode needs $fast_mb MB for the miner); $avail_mb MB available"
  fi
fi
if [ "$avail_mb" -lt "$need_mb" ] && [ "$FORCE" != 1 ]; then
  die "only $avail_mb MB of memory available, $NODES nodes need ~$need_mb MB (D-24: stop the loop first, or pass --force)"
fi
p2p() { echo $((BASE + 100 + 10 * $1)); }
grpc() { echo $(($(p2p "$1") + 1)); }
http() { echo $(($(p2p "$1") + 2)); }

# Every port of the plan must be free: an occupied one would otherwise show up as a node that never comes up.
port_busy() { [ -n "$(ss -ltnH "( sport = :$1 )" 2>/dev/null)" ]; }
for port in "$BASE" $((BASE + 1)) $((BASE + 2)); do
  port_busy "$port" && die "port $port is in use (something else is listening; pick another range with --base-port)"
done
for i in $(seq 0 $((NODES - 1))); do
  for port in "$(p2p "$i")" "$(grpc "$i")" "$(http "$i")"; do
    port_busy "$port" && die "port $port is in use (something else is listening; pick another range with --base-port)"
  done
done

# ---- from here on a failure stops what has been started --------------------------------------------------
started=0
cleanup() {
  local rc=$?
  if [ "$rc" -ne 0 ] && [ "$started" = 1 ]; then
    echo "up.sh failed (exit $rc): stopping the half-started network (state and logs stay under $RUN)" >&2
    "$SCRIPTS/down.sh" --quiet || true
  fi
}
trap cleanup EXIT

# A regtest monerod wipes its chain at every start, so the AGC chains restart from genesis with it. (After the port
# checks above, so a refused start leaves the previous run's state alone.)
mkdir -p "$RUN"
rm -rf "$RUN/monerod" "$RUN/testnet.json" "$RUN/logs"
rm -rf "$RUN"/node* "$RUN"/proxy*     # every one, not just 0..N-1: an earlier, larger network leaves node10, node11
mkdir -p "$RUN/logs" "$RUN/results"

# ---- monerod ---------------------------------------------------------------------------------------------
mkdir -p "$RUN/monerod"
cat >"$RUN/monerod.sh" <<EOF
#!/usr/bin/env bash
exec "$MONEROD_BIN" --regtest --fixed-difficulty 1 --offline --no-igd --data-dir "$RUN/monerod" \\
  --p2p-bind-ip 127.0.0.1 --p2p-bind-port $BASE --rpc-bind-ip 127.0.0.1 --rpc-bind-port $((BASE + 1)) \\
  --zmq-rpc-bind-port $((BASE + 2)) --non-interactive --log-level 1 --disable-rpc-ban
EOF
started=1
# Story 26.8: the waits for a start. TestNet's come from its 60 s block time; LocalNet's are unchanged.
BLOCK_TIME=60 WAIT_MONEROD=60 WAIT_HTTP=60 WAIT_LISTENING=420
if [ "$NETWORK" = testnet ]; then WAIT_MONEROD=$((2 * BLOCK_TIME)) WAIT_HTTP=$((3 * BLOCK_TIME)) WAIT_LISTENING=$((7 * BLOCK_TIME)); fi
tmux new-session -d -s "$SESSION" -n monerod -x 220 -y 50 "exec bash $RUN/monerod.sh"
tmux pipe-pane -o -t "$(wtarget monerod)" "cat >> $RUN/logs/monerod.pane.log"
monerod_up() { curl -sf -m 3 "http://127.0.0.1:$((BASE + 1))/json_rpc" -d '{"jsonrpc":"2.0","id":"0","method":"get_info"}' | jq -e '.result.height >= 1' >/dev/null; }
TIMEOUT=$WAIT_MONEROD wait_for monerod_up || die "monerod did not come up (see $RUN/logs/monerod.pane.log)"
say "monerod $MONEROD_VERSION regtest up: rpc http://127.0.0.1:$((BASE + 1)), fixed difficulty 1"

# ---- configs, identities, launchers ---------------------------------------------------------------------
presets="$REPO/node/common/config/presets"
# Exactly what an operator gets by answering "y" to "Would you like to mine?": the mining variant, so the gRPC
# methods the AGC miner needs (get_agc_template, submit_agc_mined, ...) are allowed. The legacy template/submit RPCs the
# preset still names were deleted by Story 2.6m; their tokens stay so existing configs parse.
make_config() {
  local out="$1"; mkdir -p "$(dirname "$out")"; : >"$out"
  for f in a_common b_peer_seeds c_base_node_a c_base_node_b_mining_allow_methods c_base_node_c d_console_wallet \
           f_merge_mining_proxy e_validator_node h_collectibles i_indexer j_dan_wallet_daemon; do
    cat "$presets/$f.toml" >>"$out"; echo >>"$out"
  done
  # Story 16.31 (L6): the harness reads the drop counters from the health route, which an operator's preset leaves off.
  sed -i 's/^grpc_server_allow_methods = \[/&\n    "get_agc_chain_health",/' "$out"
}
declare -a PK
for i in $(seq 0 $((NODES - 1))); do
  make_config "$RUN/node$i/$NETWORK/config/config.toml"
  "$AGC_NODE" -b "$RUN/node$i" --network "$NETWORK" --init --disable-splash-screen </dev/null >/dev/null 2>&1 || true
  idf="$RUN/node$i/$NETWORK/config/base_node_id.json"
  [ -f "$idf" ] || die "agc_node --init did not create $idf"
  # The shipped log leaves out the lines for each session, which name a peer and a time. A measurement that times a session asks for them.
  if [ "${AGC_LOG_SESSIONS:-0}" = 1 ]; then
    sed -i '/^  comms::connection_manager::peer_connection:$/,/level:/s/level: info/level: debug/' "$RUN/node$i/$NETWORK/config/base_node/log4rs.yml"
  fi
  PK[$i]="$(sed '/^\/\//d' "$idf" | jq -r .public_key)"
  [[ "${PK[$i]}" =~ ^[0-9a-f]{64}$ ]] || die "node $i: $idf has no usable public_key ('${PK[$i]}')"
done
seed_of() { echo "${PK[$1]}::/ip4/127.0.0.1/tcp/$(p2p "$1")"; }
# Story 26.8: node i's pinned peers, the four on each side of it in a ring (the node takes at most 8, and both ends of a link must name each other).
pinned_of() {
  local i="$1" d j list="" seen=" $1 "
  for d in 1 2 3 4; do
    for j in $(((i + d) % NODES)) $((((i - d) % NODES + NODES) % NODES)); do
      case "$seen" in *" $j "*) continue ;; esac
      seen+="$j "; list+="${list:+,}$(seed_of "$j")"
    done
  done
  echo "$list"
}

for i in $(seq 0 $((NODES - 1))); do
  # Every node but the first seeds from node 0 and Tari's DHT does the rest. With 10 nodes that is a near-complete
  # mesh (the DHT keeps up to 8 neighbours + 4 random peers, more than there are other nodes); the measured graph is
  # what report.sh records. Fewer connections would need the DHT limits shrunk, which a 10-node network does not test.
  seeds=""
  if [ "$i" -gt 0 ] && [ "$NETWORK" = localnet ]; then seeds="$(seed_of 0)"; fi
  {
    echo '#!/usr/bin/env bash'
    echo "# node $i of the Story 4.1 private network; regenerated by up.sh. Never pipe this through tee: Ctrl-C would kill both."
    if [ "$WIDTH_PRESET" = 1 ]; then printf 'export AGC_LOCALNET_WIDTH_PRESET=%q\n' "$AGC_LOCALNET_WIDTH_PRESET"; fi
    if [ "$LIST7" = 1 ]; then printf 'export AGC_LOCALNET_LIST7_HEIGHT=%q\n' "$AGC_LOCALNET_LIST7_HEIGHT"; fi
    if [ "$FREE_DIFF" = 1 ]; then printf 'export AGC_LOCALNET_FREE_DIFFICULTY=%q\n' "$AGC_LOCALNET_FREE_DIFFICULTY"; fi
    if [ "$SMALL_SYNC" = 1 ]; then printf 'export AGC_LOCALNET_ONE_MESSAGE_LIMIT=%q\n' "$AGC_LOCALNET_ONE_MESSAGE_LIMIT"; fi
    if [ "$SMALL_SYNC" = 1 ] && [ -n "${AGC_LOCALNET_PIECE_BYTES:-}" ]; then printf 'export AGC_LOCALNET_PIECE_BYTES=%q\n' "$AGC_LOCALNET_PIECE_BYTES"; fi
    slow_prefix=""
    if is_slow "$i"; then
      echo "# Story 16.32 slow-node profile: RandomX without JIT (node-local switch, same hashes) and a CPU limit ($SLOW_LIMIT_DESC); [ESTIMATE] factor"
      echo 'export AGC_RANDOMX_NO_JIT=1'
      slow_prefix="$SLOW_LIMIT "
    fi
    printf 'exec %s%q -b %q --network %s --disable-splash-screen --grpc-enabled --grpc-address %q \\\n' \
      "$slow_prefix" "$AGC_NODE" "$RUN/node$i" "$NETWORK" "/ip4/127.0.0.1/tcp/$(grpc "$i")"
    printf '  -p %q -p %q -p %q -p %q -p %q \\\n' base_node.p2p.transport.type=tcp \
      "base_node.p2p.transport.tcp.listener_address=/ip4/127.0.0.1/tcp/$(p2p "$i")" \
      "base_node.p2p.public_addresses=/ip4/127.0.0.1/tcp/$(p2p "$i")" \
      base_node.p2p.allow_test_addresses=true base_node.use_libtor=false
    printf '  -p %q -p %q -p %q \\\n' "base_node.http_wallet_query_service.port=$(http "$i")" \
      base_node.http_wallet_query_service.listen_ip=127.0.0.1 auto_update.check_interval=0
    if [ -n "$seeds" ]; then printf '  -p %q \\\n' "localnet.p2p.seeds.peer_seeds=$seeds"; fi
    if [ "$NETWORK" = testnet ]; then     # Story 26.8: no seed of any kind, and no connection in or out except these neighbours
      if [ "$SEEDS_NOT_PINS" = 1 ]; then
        printf '  -p %q -p %q \\\n' testnet.p2p.seeds.dns_seeds= "testnet.p2p.seeds.peer_seeds=$(pinned_of "$i")"
      else
        printf '  -p %q -p %q \\\n' testnet.p2p.seeds.dns_seeds= testnet.p2p.seeds.peer_seeds=
        printf '  -p %q -p %q \\\n' "base_node.pinned_peers=$(pinned_of "$i")" base_node.connect_only=true
      fi
    fi
    if is_pruned "$i"; then echo '  --prune-proofs \'; fi
    echo '  "$@"'
  } >"$RUN/node$i/start.sh"
done

# ---- start the nodes -------------------------------------------------------------------------------------
for i in $(seq 0 $((NODES - 1))); do
  tmux new-window -d -t "$SESSION_T:" -n "node$i" "exec bash $RUN/node$i/start.sh"
  tmux pipe-pane -o -t "$(wtarget "node$i")" "cat >> $RUN/logs/node$i.pane.log"
  # D-114: the AGC route, not the legacy /get_tip_info. A node on the AGC note model answers 200 with a `health` field from the first
  # block of life; before the genesis is applied it answers {"agc":true,"has_tip":false,...}, still 200, so this waits for the port only.
  http_up() { local b; b="$(curl -sf -m 2 "http://127.0.0.1:$(http "$1")/get_agc_tip")" && grep -q '"health"' <<<"$b"; }
  TIMEOUT=$WAIT_HTTP wait_for http_up "$i" || die "node $i did not open its HTTP port (see $RUN/logs/node$i.pane.log)"
done
say "$NODES agc_node processes started; waiting for every node to reach the Listening state"
listening() { tmux capture-pane -p -t "$(wtarget "node$1")" | grep -q 'State: Listening'; }
# A fresh network has no peers to bootstrap from, so node 0 waits out its 120 s DHT bootstrap timeout (the
# Story 1.8 spike saw the same); the others follow within seconds of it.
for i in $(seq 0 $((NODES - 1))); do
  TIMEOUT=$WAIT_LISTENING wait_for listening "$i" || die "node $i never reached Listening (see $RUN/logs/node$i.pane.log)"
done
say "all $NODES nodes are Listening"

say "no proxies (Story 2.6x): mine nodes $MINERS with agc_miner (testnet/scripts/agc_live.py)"

# ---- record the plan -------------------------------------------------------------------------------------
{
  echo '{'
  echo "  \"session\": \"$SESSION\", \"run_dir\": \"$RUN\", \"network\": \"$NETWORK\", \"nodes\": $NODES,"
  echo "  \"topology\": \"mesh\", \"base_port\": $BASE, \"miners\": [$MINERS], \"proxies\": false, \"build\": $BUILD_JSON,"
  echo "  \"xmr_addr\": \"$XMR_ADDR\", \"monerod\": {\"rpc\": \"http://127.0.0.1:$((BASE + 1))\", \"version\": \"$MONEROD_VERSION\", \"bin\": \"$MONEROD_BIN\"},"
  # Story 16.32: only written when asked for, so a default network's testnet.json stays byte-identical (the golden record). A missing key means false / none.
  if [ "$WIDTH_PRESET" = 1 ] || [ "${#SLOW_LIST[@]}" -gt 0 ]; then
    slow_json="$(for m in "${SLOW_LIST[@]}"; do printf '%s\n' "$m"; done | jq -s -c --arg limit "${SLOW_LIMIT_DESC:-}" 'map({i: ., randomx_jit: false, randomx_flags: "FLAG_DEFAULT", env: "AGC_RANDOMX_NO_JIT=1", cpu_limit: $limit, slowdown_factor: "[ESTIMATE] not measured against a real slow board"})')"
    echo "  \"width_preset\": $([ "$WIDTH_PRESET" = 1 ] && echo true || echo false), \"width_preset_binary\": \"$WIDTH_PRESET_BINARY\", \"slow_nodes\": ${slow_json:-[]},"
  fi
  # Story 19.17a (DW-2191): written only when armed, beside the width preset, so a default network's testnet.json stays byte-identical (the golden record).
  if [ "$FREE_DIFF" = 1 ]; then echo "  \"free_difficulty\": true,"; fi
  echo '  "node": ['
  for i in $(seq 0 $((NODES - 1))); do
    sep=,; [ "$i" -eq $((NODES - 1)) ] && sep=
    echo "    {\"i\": $i, \"pk\": \"${PK[$i]}\", \"window\": \"node$i\", \"p2p\": $(p2p "$i"), \"grpc\": $(grpc "$i"), \"http\": \"http://127.0.0.1:$(http "$i")\", \"proxy\": null, \"dir\": \"$RUN/node$i\"}$sep"
  done
  echo '  ]'
  echo '}'
} | jq . >"$RUN/testnet.json"

if [ "$NETWORK" = testnet ]; then
  cat <<EOF

The private network is up: $NODES agc_node (testnet rules, loopback only), monerod $MONEROD_VERSION regtest, one miner at node ${MINER_LIST[0]}.
  watch it (read-only):  tmux attach -r -t $SESSION        (windows: monerod, node0..node$((NODES - 1)))
  next:                  testnet/scripts/mine.sh --blocks 10        (real RandomX work: it measures this machine and says how long a block takes)
  stop:                  testnet/scripts/down.sh
  state, logs, results:  $RUN
EOF
  exit 0
fi

cat <<EOF

The private network is up: $NODES agc_node (localnet), monerod $MONEROD_VERSION regtest, no proxies (mine with agc_miner; miners named: $MINERS).
  watch it (read-only):  tmux attach -r -t $SESSION        (windows: monerod, node0..node$((NODES - 1)))
  next:                  testnet/scripts/agc_live.sh all
  stop:                  testnet/scripts/down.sh
  state, logs, results:  $RUN
EOF
