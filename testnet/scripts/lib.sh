#!/usr/bin/env bash
# Shared by the Story 4.1 private-network scripts (up.sh, down.sh, ...). Source it, do not run it.
#
# The private network: one monerod regtest chain and N agc_node processes on localhost (D-24), each in its
# own tmux window of ONE session so it can be watched read-only:  tmux attach -r -t agc-testnet
# Everything it writes goes under testnet/run/ (git-ignored).

set -euo pipefail

SCRIPTS="$(cd "$(dirname "${BASH_SOURCE[0]}")" && pwd)"
REPO="$(cd "$SCRIPTS/../.." && pwd)"
RUN="$(realpath -m -- "${AGC_TESTNET_RUN:-$REPO/testnet/run}")"     # absolute: testnet.json and agcnet.py must mean the same place from any cwd
SESSION="${AGC_TESTNET_SESSION:-agc-testnet}"
CACHE="${AGC_TESTNET_CACHE:-${XDG_CACHE_HOME:-$HOME/.cache}/agc-testnet}"
BIN="${AGC_NODE_BIN_DIR:-$REPO/node/target/release}"
AGC_NODE="$BIN/agc_node"
AGC_MINER="$BIN/agc_miner"      # Story 2.6h: the AGC miner (node/applications/agc_node/src/bin/agc_miner.rs)

# Port plan, base B (default 28100), node i:  monerod p2p B, rpc B+1, zmq B+2;
#   node i: p2p B+100+10i, gRPC +1, HTTP query service +2.
BASE_PORT_DEFAULT=28100

# shellcheck disable=SC1091
source "$REPO/toolchain/pins.env"

# Regtest-only Monero payout address (the well-known public mainnet-format address the Story 1.8 spike used).
# A regtest chain has no value; nothing is ever paid to it.
XMR_ADDR=44AFFq5kSiGBoZ4NMDwYtN18obc8AemS33DBLWs3H7otXft3XjrpDtQGv7SqSsaBYBb98uNbr2VBBEt7f2wfn3RVGQBEP3A

# AGC localnet payout addresses, one per possible miner, from testnet/tools/genaddr.rs (keys are public
# constants; localnet coins have no value). Index = the node the miner mines against.
# Story 8.7d (D-206): the LocalNet Foundation signer's PUBLISHED, worthless seed (32 ASCII bytes; node/base_layer/core/src/chain_storage/
# foundation/localnet_signer.rs). Its bytes are in an agc_node iff the `localnet-foundation-signer` feature was on, so a script can tell
# which kind of binary it holds, and a CI step (testnet/scripts/check_no_localnet_seed.sh) greps a RELEASE binary for it and fails if found.
FOUNDATION_SEED="AGC-LOCALNET-WORTHLESS-FDN-KEY-1"
# Story 16.7: the second and third PUBLISHED, worthless seeds of the LocalNet 2-of-3 Foundation test set (`localnet-foundation-multisig`, same file). Their
# bytes are in a binary iff that feature was on; check_no_localnet_seed.sh greps a RELEASE binary for them as well.
FOUNDATION_SEED_2="AGC-LOCALNET-WORTHLESS-FDN-KEY-2"
FOUNDATION_SEED_3="AGC-LOCALNET-WORTHLESS-FDN-KEY-3"
# Story 23.4 (D-844): the signers are hybrid; their SLH-DSA material is the first 48 bytes of SHA-512(label ‖ n as u32 LE) with this PUBLISHED label
# (localnet_signer.rs). The label's bytes are in a binary iff `localnet-foundation-signer` was on; check_no_localnet_seed.sh greps for it beside the seeds.
FOUNDATION_SLH_LABEL="AGC/v1/localnet-foundation-slh"
# Story 12.30 (D-231 §2 (5)): the LocalNet FOUNDER CHECKPOINT key's PUBLISHED, worthless seed (node/base_layer/core/src/consensus/
# localnet_checkpoint_signer.rs). Its bytes are in a binary iff the `localnet-checkpoint-signer` feature was on; check_no_localnet_seed.sh greps
# a RELEASE binary for it as well and fails if found.
CHECKPOINT_SEED="AGC-LOCALNET-WORTHLESS-CKP-KEY-1"
# Story 23.5 (D-844): that key's SLH-DSA half is derived from this label (the first 48 bytes of SHA-512(label)); the CI grep refuses it in a release binary too.
CHECKPOINT_SLH_LABEL="AGC/v1/localnet-founder-slh"
# Story 16.25 (T8): the marker string compiled ONLY under the `localnet-small-sync-message` feature (node/base_layer/core/src/base_node/sync/agc_sync/pieces.rs):
# a LocalNet node built with it AND started with AGC_LOCALNET_ONE_MESSAGE_LIMIT=<bytes> (Story 4.8, D-826 §1 (i); the sync-pieces leg uses 1100) calls "one message"
# that many bytes, so a block above it crosses `t/agcsync/2`. Not a key; a RELEASE binary must not carry it either, and check_no_localnet_seed.sh greps for it beside the seeds.
SMALL_SYNC_MARKER="AGC-LOCALNET-SMALL-SYNC-MESSAGE-v1-NOT-FOR-RELEASE"
# Story 4.8 (T7, D-822 Q-1): the marker string compiled ONLY under the `localnet-width-preset` feature (node/base_layer/core/src/chain_storage/block_width.rs):
# a LocalNet node built with it and started with AGC_LOCALNET_WIDTH_PRESET=1 prefills both width windows with 20 MiB (a prefilled chain; transport and verify
# only; the width rule is not exercised). Not a key; a RELEASE binary must not carry it, and check_no_localnet_seed.sh greps for it beside the seeds.
WIDTH_PRESET_MARKER="AGC-LOCALNET-WIDTH-PRESET-v1-NOT-FOR-RELEASE"
# Story 17.21 (D-828, EA-11): the marker string compiled ONLY under the `test-list7` feature (node/base_layer/core/src/blocks/agc_block/lists.rs): a LocalNet node built with it and
# started with AGC_LOCALNET_LIST7_HEIGHT=<H> carries a test-only seventh list from height H (header version 1). Not a key; a RELEASE binary must not carry it, and
# check_no_localnet_seed.sh greps for it beside the seeds.
TEST_LIST7_MARKER="AGC-LOCALNET-TEST-LIST7-v1-NOT-FOR-RELEASE"
# Story 19.13b (D-834, AGC-07): the marker string compiled ONLY under the `localnet-free-difficulty` feature (node/base_layer/core/src/chain_storage/free_difficulty.rs): a LocalNet node
# built with it and started with AGC_LOCALNET_FREE_DIFFICULTY=1 runs LocalNet with its difficulty free to move (min 1, max u64::MAX) and its own genesis. Not a key; a RELEASE binary must
# not carry it, and check_no_localnet_seed.sh greps for it beside the seeds.
FREE_DIFFICULTY_MARKER="AGC-LOCALNET-FREE-DIFFICULTY-v1-NOT-FOR-RELEASE"
# Story 21.13 (D-835): the marker string compiled ONLY under the `localnet-lying-node` feature (node/applications/agc_node/src/lying_node.rs): a LocalNet node built with
# it tells wallets the lies named in AGC_LOCALNET_LIE and records their requests. A TEST TOOL, not a key; a RELEASE binary must not carry it, and
# check_no_localnet_seed.sh greps for it beside the seeds.
LYING_NODE_MARKER="AGC-LOCALNET-LYING-NODE-MARKER-9f3c1a7e5b2d4806"

# Story 6.7a (D-921 (b), layer 3): the PUBLISHED, worthless throwaway master of the city-key tool's known answers and tests (the 32 ASCII bytes of CITY_THROWAWAY_MASTER_RAW;
# node/scripts/city_seed_kat.py, node/applications/agc_node/src/city_ceremony.rs tests). It is test code: no release binary carries it, and
# check_no_localnet_seed.sh greps one for its raw bytes and its 64-character hex form, so a throwaway seed compiled into a release tool fails CI.
CITY_THROWAWAY_MASTER_HEX="4147432d574f5254484c4553532d434954592d534545442d4d41535445522d31"
CITY_THROWAWAY_MASTER_RAW="AGC-WORTHLESS-CITY-SEED-MASTER-1"

MINER_ADDRS=(
  2DWUM7G7qSrNC7WHLfYWwaGeKnLK49QtyXBqSpa4xxmh4R3chAgoggQoYGxeH66SStkVA7S8znGgoGctEm79suLzP4k3
  2DWaRyRQYHejZKcxKp5GkpsYG5a1DpFfgDQR5xjBKbq1aaqW73tN8sGM1eKdPhMa7Tt2DmNcvAndG4RUGFMinwnPu9Mm
  2DWYdUxZNiCgp3f68CTNBLHDPU6g9dCkxnq5g1uPAmrFyYXt1HSyhYpbjE5P7SmBk1U7bNSs7bLeQFB6mY8Ynh41fXvH
  2DWaMhAdZAdrnTwGjncydrEVaW5uajSvHxjS2XHxCbCtjUQBdNfWGKuMh8Y9Vx3tA3V6a1bVRASoH3WpxXy5itwCaZou
  2DWPahDeXe3AewmMWsVZFWYLqEDD9Pt8o5QJBeZQYkBSnDefdsmWVSfUZDRiAsJrHW3MB4ZDvrv7EdG6TKegz4Dba5my
  2DWgiAs2iTe37NEroGnkDb4z5FoAkFtwaaMPMx2LwN45bv76yBAxqbYsS4kdk58J3Jn2Yew56BaQn2yueAqb3vYrqJfi
  2DWgXyiSQGDjUyJVVDpJ5rBTJ4JPXk2yCsC6uyEG8LPCc8XK3wKDVJKmf9Vhu7w3vxjiBujJYc4S1JkPKnW8rhRdaW8n
  2DWUtzpez1qXb5TcVkDLfTyuPygbx7NpzGxspG3JFQh83ULe3ggenMyJtbD1QySkSesyRZW7rzYptZD424HWzRV18wjz
  2DWgPHQM7FukRYygvF1NhYaB9doBMQVrsMubiSxXiekkAkfhM1Q7ZofxwWLpNaP95XYBAf2gqJnCZvssGT3oeBeE8mzK
  2DWYEa1vxnP5fyVLuUqMLNhsTwtTAWjEdSHSJaiT4GqNpxsngFbYYSY96SBfcsMsEPYSftTSBe3FeaG9atEJRmPBAgZG
  2DWdPJBowvmGWd153cssB3ezpTATRGQy3UNVrsxnjVtTddzx5m3DP8CZHN4jt455zVrEGFpTwQUE7tG2FGiaC5u33J8V
  2DWRxjHsiPmzMNu81J4ZimYCfH7m8UYHjRX5W7YRmKEy7ZgzCUa3pxqnDACRsdKmP2pV8aPBCEqi2eB9gQBV14p77VQf
)

die() { echo "error: $*" >&2; exit 1; }
# Story 26.8: a shell driver that only works on LocalNet calls this on a running network; netcfg.py holds the words (the Python drivers' half).
require_localnet() {      # require_localnet NAME
  local network; network="$(jq -r '.network // "localnet"' "$RUN/testnet.json")" || die "cannot read $RUN/testnet.json"
  [ "$network" = localnet ] || die "$(python3 -c 'import sys; sys.path.insert(0, sys.argv[1]); import netcfg; print(netcfg.refusal(sys.argv[2]))' "$SCRIPTS" "$1")"
}
say() { echo "[$(date +%H:%M:%S)] $*"; }

# Building node/ needs libsqlite3.so on the linker path (spike S-1: install libsqlite3-dev). On a machine that
# only has it under miniconda, point AGC_SQLITE_LIBDIR there; the default is that miniconda lib dir if it exists.
# Never LD_LIBRARY_PATH: it makes protoc load the wrong libstdc++.
cargo_env() {
  local dir="${AGC_SQLITE_LIBDIR:-$HOME/miniconda3/lib}"
  if [ -d "$dir" ]; then echo "LIBRARY_PATH=$dir"; fi
}

# Re-run the calling script under a sleep inhibitor, so a laptop that suspends (a lid, an idle timer) cannot cut a run
# in half: the machine slept for five hours in the middle of the first 300-block baseline run. Best effort: no
# systemd-inhibit, or no permission to take the lock, and the script simply runs as it is. Call as:  inhibit_sleep "$@"
inhibit_sleep() {
  [ -z "${AGC_SLEEP_INHIBITED:-}" ] || return 0
  command -v systemd-inhibit >/dev/null || return 0
  # `setsid`: with a terminal, a session without that permission is asked for a password here, and the run stops
  setsid -w systemd-inhibit --what=sleep:idle --who=agc-testnet --why="private network" true >/dev/null 2>&1 </dev/null || return 0
  export AGC_SLEEP_INHIBITED=1
  exec systemd-inhibit --what=sleep:idle --who=agc-testnet --why="AGC private network: $(basename "$0")" "$0" "$@"
}

# `=` makes a tmux target an exact name match: without it tmux falls back to a prefix match, and `agc-testnet` would name
# a second network's session `agc-testnet2` (AGC_TESTNET_SESSION), or `node1` a window `node10`.
SESSION_T="=$SESSION"
wtarget() { echo "=$SESSION:=$1"; }
tmux_session_exists() { tmux has-session -t "$SESSION_T" 2>/dev/null; }

# Wait until "$@" succeeds, at most $TIMEOUT seconds (default 120), polling every 1 s.
wait_for() {      # seconds of wall clock, not loop passes: a probe that itself takes 2-3 s (curl -m) does not stretch the limit
  local timeout="${TIMEOUT:-120}" start=$SECONDS
  until "$@" >/dev/null 2>&1; do
    [ $((SECONDS - start)) -ge "$timeout" ] && return 1
    sleep 1
  done
}
