#!/usr/bin/env bash
# Story 18.19 (D-812 item 2; docs/operations/incident-runbook.md section 3.1): the TIMED RE-KEY DRILL on a LocalNet, from "key stolen" to "new key in force".
# A thief holding a city's key registers an award; the director makes a batch, the two halves are signed apart from two hybrid key files kept apart, the batch is
# combined, submitted and mined; the city is frozen, switches 3 epochs later, and takes its first item under the new key. Every step is timestamped.
#
#   testnet/scripts/rekey_drill.sh [--city C] [--node I]     on a running LocalNet (node I takes the submissions; node 0 mines). Records to
#                                                            testnet/results/story-18-19/
#   testnet/scripts/rekey_drill.sh --offline DIR             the signing pieces alone, no network (what the unit test runs); DIR must not exist
#
# The network needs a node AND an agc_pay built with BOTH LocalNet signers (published, worthless keys; without them LocalNet has no Foundation signer
# and no founder key, and no re-key can verify there):
#   AGC_CARGO_FLAGS="--features localnet-checkpoint-signer" testnet/scripts/up.sh --build
#   (cd node && cargo build --release -p agc_node --bins --examples --features localnet-foundation-signer,localnet-checkpoint-signer)
# (add --no-default-features to both on a machine without autotools). NEVER run a ten-node network beside a loop run; stop it with down.sh.
# ⛔ LocalNet only, throwaway and published keys only. ⚠️ Stories 23.3 to 23.5 (D-844): the replacement CITY key, the FOUNDATION key and the FOUNDER key each
# hold two secrets (Ed25519 and SLH-DSA), and each is a clear 160-hex file of this run's own directory (LocalNet's form for published and throwaway keys).
# ⚠️ Story 23.6 built the sealed hybrid store; this drill does not exercise it, so its timings include no passphrase and no argon2id.
# The TestNet drill is Stories 6.7's and 6.8's, with people and two real machines. This one runs both "machines" as two directories on one host: it
# times the tool and the chain, not the people or the courier.
source "$(dirname "${BASH_SOURCE[0]}")/lib.sh"

OFFLINE="" CITY=7 NODE=1
while [ $# -gt 0 ]; do
  case "$1" in
    --offline) OFFLINE="${2:?--offline needs a directory}"; shift 2 ;;
    --city) CITY="$2"; shift 2 ;;
    --node) NODE="$2"; shift 2 ;;
    -h|--help) sed -n '2,20p' "$0"; exit 0 ;;
    *) die "unknown option: $1" ;;
  esac
done

AGC_SIGN="${AGC_SIGN:-$BIN/agc_sign}"
AGC_PAY="${AGC_PAY:-$BIN/examples/agc_pay}"
sign_tool() { "$AGC_SIGN" "$@"; }
pay_tool() { "$AGC_PAY" "$@"; }

text_hex() { printf '%s' "$1" | od -An -vtx1 | tr -d ' \n'; }

# new_city_key FILE: a new hybrid key, BOTH halves' secrets (Story 23.3, D-844): 160 hex characters in a 0600 file (the interim LocalNet form); prints its hybrid
# public key (128 hex). A city's replacement key, and in the offline pieces the throwaway Foundation and founder keys too (Stories 23.4 and 23.5).
new_city_key() {
  ( umask 077; head -c 80 /dev/urandom | od -An -vtx1 | tr -d ' \n' >"$1"; printf '\n' >>"$1" )
  sign_tool city-key-public --network localnet --key-file "$1"
}

# localnet_foundation_key FILE: the key file of LocalNet's PUBLISHED, worthless Foundation signer (Story 23.4): the seed's 32 bytes, then the first 48 bytes of
# SHA-512(label ‖ 1 as u32 LE) (localnet_signer.rs).
localnet_foundation_key() {
  ( umask 077; { text_hex "$FOUNDATION_SEED"; { printf '%s' "$FOUNDATION_SLH_LABEL"; printf '\x01\x00\x00\x00'; } | sha512sum | cut -c1-96; } | tr -d '\n' >"$1"; printf '\n' >>"$1" )
}

# localnet_founder_key FILE: the key file of LocalNet's PUBLISHED, worthless founder checkpoint key (Story 23.5): the seed's 32 bytes, then the first 48 bytes of
# SHA-512(label) (localnet_checkpoint_signer.rs).
localnet_founder_key() {
  ( umask 077; { text_hex "$CHECKPOINT_SEED"; printf '%s' "$CHECKPOINT_SLH_LABEL" | sha512sum | cut -c1-96; } | tr -d '\n' >"$1"; printf '\n' >>"$1" )
}

# two_halves DIR REVISION NOT_AFTER NEW_PUBLIC [extra signing flags]: make, copy to two "machines", sign each half from its own key, combine.
two_halves() {
  local dir="$1" revision="$2" not_after="$3" new_public="$4"; shift 4
  sign_tool rekey-make --network localnet --city "$CITY" --new-key "$new_public" --revision "$revision" --not-after-epoch "$not_after" \
    --reason-code 1 --reason "drill: the city key was stolen" --out "$dir/batch.hex" >/dev/null
  cp "$dir/batch.hex" "$dir/machine-a/batch.hex"
  cp "$dir/batch.hex" "$dir/machine-b/batch.hex"
  sign_tool rekey-sign-foundation --network localnet --batch "$dir/machine-a/batch.hex" --key-file "$dir/machine-a/foundation.key" "$@" >/dev/null
  sign_tool rekey-sign-founder --network localnet --batch "$dir/machine-b/batch.hex" --key-file "$dir/machine-b/founder.key" "$@" >/dev/null
  sign_tool rekey-combine "$dir/machine-a/batch.hex" "$dir/machine-b/batch.hex" --out "$dir/combined.hex" >/dev/null
}

# ---- the offline pieces --------------------------------------------------------------------------------------
if [ -n "$OFFLINE" ]; then
  [ ! -e "$OFFLINE" ] || die "$OFFLINE exists"
  mkdir -p "$OFFLINE/machine-a" "$OFFLINE/machine-b"
  [ -x "$AGC_SIGN" ] || die "no agc_sign at $AGC_SIGN (set AGC_SIGN)"
  f_public="$(new_city_key "$OFFLINE/machine-a/foundation.key")"
  c_public="$(new_city_key "$OFFLINE/machine-b/founder.key")"
  new_public="$(new_city_key "$OFFLINE/new-city.key")"
  # Throwaway keys that no network names: the policy check is off, and the verify names them.
  two_halves "$OFFLINE" 1 1 "$new_public" --no-policy-check
  sign_tool rekey-verify --network localnet "@$OFFLINE/combined.hex" --foundation-key "$f_public" --founder-key "$c_public" >/dev/null
  printf '{"code":"%s","city":%s,"total":"1000000000","schedule":[10000],"commitment":"%s","expiry_epoch":6}\n' \
    "$(printf '01%.0s' $(seq 32))" "$CITY" "$(printf '00%.0s' $(seq 31))09" >"$OFFLINE/first.json"
  sign_tool award --network localnet --terms "$OFFLINE/first.json" --key-file "$OFFLINE/new-city.key" --no-policy-check --out "$OFFLINE/first.hex" --yes >/dev/null
  echo "offline pieces: PASS (keys made, batch made, two halves, combined, verified; the first award under the new key signed)"
  exit 0
fi

# ---- the drill, on a running LocalNet ------------------------------------------------------------------------
inhibit_sleep --city "$CITY" --node "$NODE"
[ -f "$RUN/testnet.json" ] || die "no network at $RUN: testnet/scripts/up.sh first (see the header for the build)"
require_localnet rekey_drill.sh
[ -x "$AGC_SIGN" ] && [ -x "$AGC_PAY" ] || die "missing $AGC_SIGN or $AGC_PAY (see the header for the build)"
for seed in "$FOUNDATION_SEED" "$CHECKPOINT_SEED"; do
  grep -qa "$seed" "$AGC_NODE" || die "$AGC_NODE lacks a LocalNet signer ($seed): no re-key can verify on it (see the header for the build)"
done
grpc_of() { echo "127.0.0.1:$(jq -er ".node[$1].grpc" "$RUN/testnet.json")"; }
AT="$(grpc_of "$NODE")"

RESULTS="$REPO/testnet/results/story-18-19"
mkdir -p "$RESULTS"
STAMP="$(date -u +%Y%m%dT%H%M%SZ)"
RECORD="$RESULTS/rekey_drill-$STAMP.txt"
WORK="$(mktemp -d "$RUN/rekey-drill.XXXXXX")"     # key files, batches and award files of this run only
mkdir -p "$WORK/machine-a" "$WORK/machine-b"
note() { say "$*"; echo "$(date -u +%Y-%m-%dT%H:%M:%S.%3NZ)  $*" >>"$RECORD"; }
declare -A AT_MS
stamp() {     # stamp NAME [DETAIL]: one of the drill's timed steps
  AT_MS["$1"]="$(date +%s%3N)"
  note "STAMP $1${2:+  ($2)}"
}
finish() {
  local rc=$?
  [ "$rc" -eq 0 ] || note "FAILED (exit $rc): the drill did not complete"
}
trap finish EXIT

state() { pay_tool rekey-state "$CITY" --node "$AT"; }
field() { state | jq -r "$1"; }
# mine N: N blocks on node 0 with agc_miner, the way agc_live.py mines (up.sh starts no merge-mining proxy since Story 2.6x, so the proxy path of
# `agcnet.py mine` has nothing to talk to; the server's first live run of this drill, 2026-11-26, found it).
mine() {
  "$BIN/agc_miner" --fail-fast --grpc "http://$(grpc_of 0)" --network localnet --miner-index 0 --blocks "$1" --pause-ms 300 \
    --monerod "$(jq -er .monerod.rpc "$RUN/testnet.json")" --xmr-addr "$(jq -er .xmr_addr "$RUN/testnet.json")" \
    >>"$WORK/mine.log" 2>&1 || die "mining failed (see $WORK/mine.log)"
}
# mine_until JQ_CONDITION LIMIT: one block at a time until the city's state satisfies it, as node $NODE reads it.
mine_until() {
  local i
  for i in $(seq "$2"); do
    sleep 0.5
    if [ "$(field "$1")" = true ]; then return 0; fi
    mine 1
  done
  sleep 2
  [ "$(field "$1")" = true ] || die "not reached within $2 blocks: $1 (state: $(state))"
}
# A city's outflow as the node reports it: a number, or a failure. A read that fails or says nothing is never "it changed".
outflow() {
  local v
  v="$(pay_tool counter --city "$CITY" --node "$AT" | jq -er .outflow)" || return 1
  [[ "$v" =~ ^[0-9]+$ ]] || return 1
  printf '%s\n' "$v"
}
rose() { python3 -c 'import sys; sys.exit(0 if int(sys.argv[2]) > int(sys.argv[1]) else 1)' "$1" "$2"; }
# mined_rise BEFORE WHAT: mines until the city's outflow is a number ABOVE BEFORE.
mined_rise() {
  local i now
  for i in $(seq 15); do
    mine 1
    sleep 0.5
    if now="$(outflow)" && rose "$1" "$now"; then return 0; fi
  done
  die "$2 was not mined: the city's outflow was not read above $1"
}
accepted() {     # accepted JSON WHAT
  jq -e '.result == "accepted"' <<<"$1" >/dev/null || die "$2: expected an acceptance, got $1"
}
# What the node's REPLY holds when it refuses an award for the reason drilled (over gRPC it reads "award 0 was refused: <reason>"; the live-node test
# `story_18_19_the_halves_combine_and_the_node_accepts_the_batch` provokes both). A refusal for any OTHER reason proves nothing and fails the drill.
FROZEN="CityKeyBeingReplaced"
BAD_SIG="the signature does not verify under the city's own key"
DUPLICATE="duplicate C"
refused_for() {     # refused_for JSON REASON WHAT
  jq -e --arg why "$2" '.result == "rejected" and .code == "InvalidArgument" and (.reason | contains($why))' <<<"$1" >/dev/null \
    || die "$3: expected a refusal naming \"$2\", got $1"
}

note "AGC re-key drill, LocalNet, city $CITY, submissions to node $NODE ($AT). [CANDIDATE]; throwaway and published keys; not external review."
note "commit $(git -C "$REPO" rev-parse HEAD) ($(git -C "$REPO" status --porcelain -- node testnet/scripts | wc -l) uncommitted files under node/ and testnet/scripts/)"
note "host $(uname -n); agc_node sha256 $(sha256sum "$AGC_NODE" | cut -d' ' -f1); agc_sign sha256 $(sha256sum "$AGC_SIGN" | cut -d' ' -f1); agc_pay sha256 $(sha256sum "$AGC_PAY" | cut -d' ' -f1)"

# The city needs an epoch behind it to have something a thief can commit.
mine_until '.tip_epoch >= 1' 25
revision=$(( $(field '.rekey.revision // 0') + 1 ))
[ "$(field '.rekey.pending // false')" = false ] || die "city $CITY already has a re-key pending: pick another with --city"
[ "$revision" = 1 ] || die "city $CITY was re-keyed before on this chain: the thief here holds its GENESIS key; pick another with --city"

# The director's signing machines are prepared BEFORE the theft, as at a ceremony: the two authority keys apart (both clear LocalNet key files here).
localnet_foundation_key "$WORK/machine-a/foundation.key"
localnet_founder_key "$WORK/machine-b/founder.key"
# The node's binary was checked above; this one signs. A throwaway batch, signed under the policy check and verified under LocalNet's own sets BEFORE
# the theft: an agc_sign without both signers stops the drill here, not after the thief has spent this chain's one drill of the city. Never submitted.
mkdir -p "$WORK/probe/machine-a" "$WORK/probe/machine-b"
cp "$WORK/machine-a/foundation.key" "$WORK/probe/machine-a/foundation.key"
cp "$WORK/machine-b/founder.key" "$WORK/probe/machine-b/founder.key"
probe_public="$(new_city_key "$WORK/probe/new-city.key")"
two_halves "$WORK/probe" "$revision" "$(( $(field .tip_epoch) + 1 ))" "$probe_public" \
  && sign_tool rekey-verify --network localnet "@$WORK/probe/combined.hex" >/dev/null \
  || die "$AGC_SIGN cannot sign and verify a LocalNet re-key: build it with both LocalNet signer features (see the header)"
rm -rf "$WORK/probe"

# ---- key stolen: the thief registers an award with the city's key ---------------------------------------------
expiry=$(( $(field .tip_epoch) + 6 ))
stamp "key stolen" "city $CITY's key (LocalNet's published one) is in a thief's hands"
before="$(outflow)" || die "the city's outflow cannot be read"
# --no-preflight: the node judges the award; agc_pay's local headroom courtesy is not part of what is drilled.
reply="$(pay_tool award --city "$CITY" --total 1000000000 --expiry-epoch "$expiry" --out "$WORK/thief.json" --node "$AT" --no-preflight)"
accepted "$reply" "the thief's award"
mined_rise "$before" "the thief's award"
note "the thief's award is in a block (epoch $(field .tip_epoch))"

# ---- the director's response ----------------------------------------------------------------------------------
new_public="$(new_city_key "$WORK/new-city.key")"
not_after=$(( $(field .tip_epoch) + 1 ))
two_halves "$WORK" "$revision" "$not_after" "$new_public"
sign_tool rekey-verify --network localnet "@$WORK/combined.hex" >>"$RECORD"
note "batch made, signed in two halves from two keys kept apart, combined and verified (revision $revision, not_after_epoch $not_after, new key $new_public)"
# rekey-submit exits non-zero on a refusal, and still prints the node's reply: keep it for the record.
reply="$(pay_tool rekey-submit "$WORK/combined.hex" --node "$AT")" || die "the re-key batch was not accepted: ${reply:-no reply}"
accepted "$reply" "the re-key batch"
stamp "batch submitted" "node's reply: $reply"
mine_until ".rekey.revision == $revision" 15
sealed="$(state)"
switch_epoch="$(jq -r .rekey.switch_epoch <<<"$sealed")"
stamp "in a block" "seal height $(jq -r .rekey.seal_height <<<"$sealed"), switch epoch $switch_epoch"
note "state after the seal: $sealed"
[ "$(jq -r .rekey.pending <<<"$sealed")" = true ] || die "the re-key is not pending after its seal"
reply="$(pay_tool award --city "$CITY" --total 1000000000 --expiry-epoch "$expiry" --out "$WORK/thief-2.json" --node "$AT" --no-preflight)"
refused_for "$reply" "$FROZEN" "a second award with the stolen key while the re-key is pending"
note "the stolen key is frozen: $reply"

# ---- the switch -------------------------------------------------------------------------------------------------
mine_until ".revision_in_force == $revision" 60
[ "$(field .key_in_force)" = "$new_public" ] || die "the key in force is not the new key: $(state)"
stamp "new key in force" "tip epoch $(field .tip_epoch)"
expiry=$(( $(field .tip_epoch) + 6 ))
reply="$(pay_tool award --city "$CITY" --total 1000000000 --expiry-epoch "$expiry" --out "$WORK/thief-3.json" --node "$AT" --no-preflight)"
refused_for "$reply" "$BAD_SIG" "an award with the stolen key after the switch"
note "the stolen key is dead: $reply"

# ---- the first item under the new key ---------------------------------------------------------------------------
# agc_pay builds the terms (without --node it submits nothing); the award is signed with the new city key's file (both halves, Story 23.3).
pay_tool award --city "$CITY" --total 1000000000 --expiry-epoch "$expiry" --out "$WORK/first.json" >/dev/null
sign_tool award --network localnet --terms "$WORK/first.json" --key-file "$WORK/new-city.key" --no-policy-check --out "$WORK/first.hex" --yes >/dev/null
before="$(outflow)" || die "the city's outflow cannot be read"
# --kind award: the tool does not guess a kind from a length (an award and a stage action were both 161 bytes when this was found, the server's first live run, 2026-11-26)
reply="$(sign_tool submit --grpc "$AT" --kind award "@$WORK/first.hex")"
mined_rise "$before" "the first award under the new key"
# That it is THIS item the chain holds: offered again, the node refuses it as an award it already has.
if again="$(sign_tool submit --grpc "$AT" --kind award "@$WORK/first.hex" 2>&1)"; then die "the node took the same award twice: $again"; fi
[[ "$again" == *"(InvalidArgument)"*"$DUPLICATE"* ]] || die "the first award is not shown to be on the chain: offered again, the node said: $again"
stamp "first item under the new key" "$reply; mined; offered again: $again"

elapsed() { awk -v a="${AT_MS[$1]}" -v b="${AT_MS[$2]}" 'BEGIN { printf "%.1f s", (b - a) / 1000 }'; }
note "ELAPSED key stolen -> batch submitted: $(elapsed "key stolen" "batch submitted")"
note "ELAPSED key stolen -> in a block: $(elapsed "key stolen" "in a block")"
note "ELAPSED key stolen -> new key in force: $(elapsed "key stolen" "new key in force")"
note "ELAPSED key stolen -> first item under the new key: $(elapsed "key stolen" "first item under the new key")"
note "These are a LocalNet's: 10-block epochs, difficulty 1, blocks mined as fast as the script asks, no person and no courier in the loop. On MainNet the"
note "new key is in force REKEY_DELAY_EPOCHS epochs after the seal (docs/mechanisms.md section 2); what a 24-hour response must beat is the seal, not the switch."
rm -rf "$WORK"
say "PASS: recorded in $RECORD"
