#!/usr/bin/env bash
# Story 28.7: "report a problem". Writes ONE plain text file that a person reads before sending it. It sends nothing anywhere.
# docs/operations/report-a-problem.md. `[CANDIDATE]`: nothing here is audited (I-9).
#
# THE RULE: an ALLOW-LIST. No line of a log or of the settings is copied. A line is matched against a short list of known shapes, and only the
# numbers, fixed words and source-code places of that shape are written again. What matches nothing is left out. A new log message is therefore
# left out until it is added here: add only a shape whose every captured part cannot name a person, a machine, money or a payment.
#
# A shell script and not a subcommand of the node: it works when the node does not start at all, and a person can read what it does.
set -u
export LC_ALL=C
umask 077

MAX_BYTES=131072 # the whole report
MAX_LINES=120    # of each log, after equal lines are counted together
MAX_MATCHED=10000 # lines of one log looked at
MAX_READ=2000000 # bytes read from the end of each log
HERE="$(cd "$(dirname "${BASH_SOURCE[0]}")" && pwd)"
programs="$HERE" base="${HOME:-/nonexistent}/.tari" network="" port="" out="" miner_log="" wallet_log=""

usage() {
  cat <<'USAGE'
usage: ./agc-report.sh [--network testnet|localnet|mainnet] [--base-path DIR] [--http-port N]
                       [--miner-log FILE] [--wallet-log FILE] [--out FILE]
Writes one text file, agc-report-<time>.txt, in the current directory. It sends nothing.
--base-path: the node's base path (default ~/.tari). --miner-log, --wallet-log: a file that holds what that program printed.
USAGE
}
while [ $# -gt 0 ]; do
  case "$1" in
    -h | --help) usage; exit 0 ;;
    --network | --base-path | --http-port | --out | --miner-log | --wallet-log | --programs)
      [ $# -ge 2 ] || { usage >&2; exit 2; }
      case "$1" in
        --network) network="$2" ;;
        --base-path) base="$2" ;;
        --http-port) port="$2" ;;
        --out) out="$2" ;;
        --miner-log) miner_log="$2" ;;
        --wallet-log) wallet_log="$2" ;;
        --programs) programs="$2" ;;
      esac
      shift 2 ;;
    *) usage >&2; exit 2 ;;
  esac
done
case "$network" in "" | testnet | localnet | mainnet) ;; *) usage >&2; exit 2 ;; esac
[[ "$port" =~ ^[0-9]{0,5}$ ]] || { usage >&2; exit 2; }
if [ -z "$network" ]; then
  for n in testnet localnet mainnet; do
    [ -d "$base/$n" ] && { network="$n"; break; }
  done
  network="${network:-testnet}"
fi
if [ -z "$port" ]; then
  case "$network" in mainnet) port=9000 ;; testnet) port=9005 ;; localnet) port=9003 ;; esac
fi
[ -n "$out" ] || out="agc-report-$(date -u +%Y%m%dT%H%M%SZ).txt"
[ ! -e "$out" ] || { echo "agc-report: the output file exists already; give another --out" >&2; exit 1; }

unread() { echo "could not read: $*"; }

# A source file as the program names it, without whatever stood before the crate's own folder (a build of your own holds your home path there).
# It and node_words answer in REPLY: a subshell for each of thousands of lines would take minutes.
place() {
  if [[ "$1" =~ (([A-Za-z0-9_.+-]+/)?src/[A-Za-z0-9_./+-]+)$ ]]; then REPLY="${BASH_REMATCH[1]}"; else REPLY="${1##*/}"; fi
}

# The names of the node's drop counters (drop_counters.rs). The warning of one ends with words about a peer, after "last:", which are never written.
DROP_NAMES=" relay.no_connection_list relay.queue_full relay.attempts_spent relay.retry_window relay.retry_queue_full relay.deferred \
block_relay.queue_full block_relay.tip_unreadable block_relay.superseded block_relay.no_connection_list block_relay.no_permit block_relay.send_failed \
block_relay.over_frame block_relay.catching_up sync.no_connection_list sync.no_work_box sync.ceiling sync.gate_busy sync.set_aside "

# The node's messages that may be written: words made here from the captured numbers and fixed words.
node_words() {
  local m="$1"
  if [[ "$m" =~ ^Starting\ Minotari\ Base\ Node\ version:\ ([0-9]+\.[0-9]+\.[0-9]+[A-Za-z0-9.+-]*)$ ]]; then REPLY="node started, version ${BASH_REMATCH[1]}"
  elif [[ "$m" =~ ^Connectivity\ is\ (ONLINE|DEGRADED|OFFLINE)\ \(([0-9]+)/([0-9]+)\ connections\) ]]; then
    REPLY="connectivity ${BASH_REMATCH[1]} (${BASH_REMATCH[2]}/${BASH_REMATCH[3]} connections)"
  elif [[ "$m" =~ ^AGC_ALERT\ (raise|clear)\ ([a-z_]+)(:|$) ]]; then REPLY="alert ${BASH_REMATCH[1]} ${BASH_REMATCH[2]}"
  elif [[ "$m" =~ ^Exiting\ with\ code\ \(([0-9]+)\) ]]; then REPLY="the node exited with code ${BASH_REMATCH[1]}"
  elif [[ "$m" =~ ^([a-z_]+\.[a-z_]+):\ ([0-9]+)\ since\ the\ last\ warning\ \(cumulative\ ([0-9]+)\)\;\ last: ]] &&
    [[ "$DROP_NAMES" == *" ${BASH_REMATCH[1]} "* ]]; then
    REPLY="drop ${BASH_REMATCH[1]}: ${BASH_REMATCH[2]} since the last warning (cumulative ${BASH_REMATCH[3]})"
  else return 1; fi
}

# The node's log files (the shape of log4rs_sample.yml). A warning or an error is written as time, level, target and place in the source;
# its message only when node_words knows it. An information line is written only when node_words knows it.
node_log() {
  local line re='^([0-9]{4}-[0-9]{2}-[0-9]{2} [0-9]{2}:[0-9]{2}:[0-9]{2})(\.[0-9]+)? \[([a-z0-9_]+(::[a-z0-9_]+)*)\] (\[[^]]*\] )?(INFO|WARN|ERROR) +(.*) // ([A-Za-z0-9_./+-]+):([0-9]+)$'
  local when target level message file num words
  while IFS= read -r line; do
    [[ "$line" =~ $re ]] || continue
    when="${BASH_REMATCH[1]}" target="${BASH_REMATCH[3]}" level="${BASH_REMATCH[6]}" message="${BASH_REMATCH[7]}" file="${BASH_REMATCH[8]}" num="${BASH_REMATCH[9]}"
    if node_words "$message"; then words="$REPLY"
    elif [ "$level" = INFO ]; then continue
    else words="(message left out)"; fi
    place "$file"
    echo "$when $level $target $REPLY:$num $words"
  done
}

panic_words() {
  local line="$1"
  if [[ "$line" =~ ^Panic\ at\ .*\ file:\ \'([A-Za-z0-9_./+-]+)\',\ line:\ ([0-9]+): ]] ||
    [[ "$line" =~ panicked\ at\ ([A-Za-z0-9_./+-]+):([0-9]+):[0-9]+ ]]; then
    local num="${BASH_REMATCH[2]}"
    place "${BASH_REMATCH[1]}"
    echo "panic at $REPLY:$num (message left out)"
  else return 1; fi
}

# What agc_miner prints: its block lines (JSON) and its own words on standard error.
miner_lines() {
  local line words w
  while IFS= read -r line; do
    if panic_words "$line"; then :
    elif [[ "$line" =~ ^\{.*\"height\":([0-9]+) ]]; then echo "block mined at height ${BASH_REMATCH[1]}"
    elif [[ "$line" =~ ^agc_miner:\ mining\ again,\ after\ ([0-9]+)\ failed ]]; then echo "mining again, after ${BASH_REMATCH[1]} failed attempt(s)"
    elif [[ "$line" =~ ^agc_miner:\ the\ tip\ moved ]]; then echo "the tip moved"
    elif [[ "$line" =~ ^agc_miner:\ height\ ([0-9]+)\ solved: ]]; then echo "solved height ${BASH_REMATCH[1]}"
    elif [[ "$line" =~ ^agc_miner:\ note:\ the\ node\ DEGRADED ]]; then echo "the node degraded a template"
    elif [[ "$line" =~ ^agc_miner: ]]; then
      words="an error (message left out)"
      for w in "the node does not answer as it should" "the node did not take the block" "the node keeps naming a tip that is not its template's parent" \
        "the Monero daemon does not answer as it should" "the node refused the block" "there is no coinbase key for this height yet" "the solver failed"; do
        [[ "$line" == "agc_miner: $w: "* ]] && words="$w"
      done
      echo "$words"
    fi
  done
}

# What agc-wallet prints holds addresses, amounts and seed words, so almost nothing of it is known to be safe.
wallet_lines() {
  local line
  while IFS= read -r line; do
    if panic_words "$line"; then :
    elif [[ "$line" =~ ^agc-wallet\ ([0-9]+\.[0-9]+\.[0-9]+[A-Za-z0-9.+-]*)$ ]]; then echo "agc-wallet ${BASH_REMATCH[1]}"
    elif [[ "$line" =~ ^cannot\ reach\ .*\ over\ TLS: ]]; then echo "cannot reach the node over TLS"
    elif [[ "$line" =~ ^cannot\ reach\  ]]; then echo "cannot reach the node"
    elif [[ "$line" =~ ^usage:\ agc-wallet ]]; then echo "a command line the wallet did not understand"
    elif [ "$line" = "input ended" ]; then echo "input ended"
    fi
  done
}

# Counts together the lines that differ only in their time (and, for a drop counter, in its numbers): "first .. last xN", with the newest numbers,
# in the order of each one's last time.
collapse() {
  awk '
    { t = ""; rest = $0 }
    /^[0-9][0-9][0-9][0-9]-[0-9][0-9]-[0-9][0-9] [0-9][0-9]:[0-9][0-9]:[0-9][0-9] / { t = substr($0, 1, 19); rest = substr($0, 21) }
    {
      key = rest; at = index(rest, " drop ")
      if (at) { tail = substr(rest, at); gsub(/[0-9]+/, "#", tail); key = substr(rest, 1, at - 1) tail }
      if (!(key in n)) first[key] = t
      n[key]++; last[key] = t; text[key] = rest; order[key] = NR
    }
    END {
      for (k in n) {
        if (n[k] == 1) line = (last[k] == "" ? "" : last[k] " ") text[k]
        else line = (last[k] == "" ? "" : first[k] " .. " last[k] " ") "x" n[k] " " text[k]
        printf "%d\t%s\n", order[k], line
      }
    }' | sort -n | cut -f2-
}

# section TITLE FILE FILTER PREFILTER
section() {
  local title="$1" file="$2" filter="$3" pre="$4" got
  echo
  echo "== $title"
  if [ -z "$file" ]; then unread "no file given"; return; fi
  if [ ! -f "$file" ] || [ ! -r "$file" ]; then unread "the file is not there or not readable"; return; fi
  got="$(tail -c "$MAX_READ" -- "$file" 2>/dev/null | grep -aE -- "$pre" | tail -n "$MAX_MATCHED" | "$filter" | collapse | tail -n "$MAX_LINES" | cut -c1-240)"
  if [ -n "$got" ]; then echo "$got"; else echo "(no line that this report knows to be safe)"; fi
}

# The version a program says, or why it says none. Only the version, or the name of a missing library, is written.
version_of() {
  local name="$1" f="$2" got rc
  if [ ! -x "$f" ]; then echo "$name: $(unread "not found beside this script")"; return; fi
  got="$(timeout 20 "$f" --version 2>&1 </dev/null)"; rc=$?
  if [[ "$rc" = 0 && "$got" =~ ^[A-Za-z_-]+\ ([0-9]+\.[0-9]+\.[0-9]+[A-Za-z0-9.+-]*)$ ]]; then echo "$name: ${BASH_REMATCH[1]}"
  elif [[ "$got" =~ error\ while\ loading\ shared\ libraries:\ (lib[A-Za-z0-9_+.-]+) ]]; then echo "$name: does not start, missing library ${BASH_REMATCH[1]%:}"
  elif [[ "$got" =~ (GLIBC_[0-9.]+|GLIBCXX_[0-9.]+).*not\ found ]]; then echo "$name: does not start, needs ${BASH_REMATCH[1]}"
  else echo "$name: $(unread "no version, exit status $rc")"; fi
}

hash_of() {
  local rel="$1" f="$programs/$1" sum listed
  [ -f "$f" ] || { echo "$rel: $(unread "not found")"; return; }
  sum="$(sha256sum < "$f" 2>/dev/null)"; sum="${sum%% *}"
  [[ "$sum" =~ ^[0-9a-f]{64}$ ]] || { echo "$rel: $(unread "no sha256")"; return; }
  listed="$(awk -v n="$rel" '$2 == n { print $1; exit }' "$programs/SHA256SUMS" 2>/dev/null)"
  if [ -z "$listed" ]; then echo "$rel: sha256 $sum (no SHA256SUMS to compare with)"
  elif [ "$listed" = "$sum" ]; then echo "$rel: sha256 $sum (as SHA256SUMS lists it)"
  else echo "$rel: sha256 $sum (DIFFERS from SHA256SUMS)"; fi
}

# One GET from the node on this machine, by bash's own TCP (a clean system has no curl).
get() {
  timeout 10 bash -c 'exec 3<>"/dev/tcp/127.0.0.1/$1" || exit 1; printf "GET %s HTTP/1.0\r\n\r\n" "$2" >&3; head -c 65536 <&3' _ "$port" "$1" 2>/dev/null
}

# Counts of established TCP connections of one process, without its own loopback ones. Addresses are compared and never written.
connections() {
  local pid="$1" fd inodes=" " got
  for fd in /proc/"$pid"/fd/*; do
    got="$(readlink "$fd" 2>/dev/null)"
    [[ "$got" =~ ^socket:\[([0-9]+)\]$ ]] && inodes+="${BASH_REMATCH[1]} "
  done
  [ "$inodes" != " " ] || { unread "the process's sockets (run this as the user who runs the node)"; return; }
  cat /proc/"$pid"/net/tcp /proc/"$pid"/net/tcp6 2>/dev/null | awk -v mine="$inodes" '
    index(mine, " " $10 " ") {
      split($2, l, ":"); split($3, r, ":")
      if ($4 == "0A") listen[l[2]] = 1
      else if ($4 == "01" && r[1] !~ /^(0100007F|00000000000000000000000001000000|0000000000000000FFFF00000100007F)$/) port[++n] = l[2]
    }
    END { for (i = 1; i <= n; i++) if (port[i] in listen) inn++; else out_++; printf "connections to other machines: %d inbound, %d outbound\n", inn, out_ }'
}

report() {
  local commit="" v pid="" count=0 p tip g h net_dir="$base/$network" conf k line
  echo "AGC problem report. [CANDIDATE]: research-grade software, not audited."
  echo "This file was written on this machine. NOTHING WAS SENT. Read all of it before you send it."
  echo "Never written here: keys, seed words, addresses, amounts, notes, payment ids, nullifiers, city choices, IP addresses, host names,"
  echo "user names, home paths, and any log message this script does not know. Times are this machine's clock."
  echo
  echo "== programs"
  version_of agc_node "$programs/bin/agc_node"
  version_of agc_miner "$programs/bin/agc_miner"
  version_of agc-wallet "$programs/bin/agc-wallet"
  commit="$(awk '$1 == "commit" { print $2; exit }' "$programs/MANIFEST.txt" 2>/dev/null)"
  if [[ "$commit" =~ ^[0-9a-f]{40}$ ]]; then echo "source commit (MANIFEST.txt): $commit"; else echo "source commit: $(unread "no MANIFEST.txt")"; fi
  for p in bin/agc_node bin/agc_miner bin/agc-wallet plonk/agc_prover; do hash_of "$p"; done

  echo
  echo "== network"
  echo "network: $network"
  g="$(timeout 20 "$programs/bin/agc_node" --network "$network" --print-genesis-id 2>/dev/null </dev/null)"
  if [[ "$g" =~ ^[0-9a-f]{64}$ ]]; then echo "genesis id of this program: $g"; else echo "genesis id of this program: $(unread "agc_node did not say it")"; fi

  echo
  echo "== machine"
  v="$(sed -n 's/^PRETTY_NAME="\{0,1\}\([A-Za-z0-9 .()\/+-]*\)"\{0,1\}$/\1/p' /etc/os-release 2>/dev/null | head -n 1)"
  echo "system: ${v:-$(unread /etc/os-release)}"
  v="$(uname -r 2>/dev/null)"; [[ "$v" =~ ^[0-9]+\.[0-9]+(\.[0-9]+)? ]] && echo "kernel: ${BASH_REMATCH[0]} $(uname -m)"
  echo "processors: $(nproc 2>/dev/null || unread nproc)"
  awk '$1 == "MemTotal:" { printf "memory: %d MiB\n", $2 / 1024 } $1 == "MemAvailable:" { printf "memory available: %d MiB\n", $2 / 1024 }' /proc/meminfo 2>/dev/null
  v="$base"; [ -d "$v" ] || v="${HOME:-/}"
  df -Pk -- "$v" 2>/dev/null | awk 'NR == 2 { printf "disk of the node'\''s data: %d MiB, %d MiB free\n", $2 / 1024, $4 / 1024 }'
  [ -d "$net_dir" ] || echo "data of this network under the base path: not found"

  echo
  echo "== node now"
  for p in $(grep -lx agc_node /proc/[0-9]*/comm 2>/dev/null); do
    p="${p#/proc/}"; count=$((count + 1)); pid="${pid:-${p%/comm}}"
  done
  if [ "$count" = 0 ]; then
    echo "agc_node processes: none"
  else
    echo "agc_node processes: $count"
    v="$(ps -o etimes= -p "$pid" 2>/dev/null | tr -d ' ')"
    if [[ "$v" =~ ^[0-9]+$ ]]; then echo "running for: $v seconds"; else echo "running for: $(unread ps)"; fi
    connections "$pid"
  fi
  tip="$(get /get_agc_tip)"
  if [[ "$tip" =~ \"height\":([0-9]+) ]]; then
    h="${BASH_REMATCH[1]}"
    echo "height: $h"
    [[ "$tip" =~ \"has_tip\":(true|false) ]] && echo "has a tip: ${BASH_REMATCH[1]}"
    [[ "$tip" =~ \"hash\":\"([0-9a-f]{64})\" ]] && echo "tip block hash: ${BASH_REMATCH[1]}"
    [[ "$tip" =~ \"health\":\"(healthy|stuck|poisoned|unavailable) ]] && echo "health: ${BASH_REMATCH[1]}"
    v="$(get '/get_agc_hash_at?height=0')"
    [[ "$v" =~ \"hash\":\"([0-9a-f]{64})\" ]] && echo "genesis id of the running node: ${BASH_REMATCH[1]}"
    v="$(get /get_agc_alerts | grep -ao '"name":"[a-z_]*"' | cut -d'"' -f4 | tr '\n' ' ')"
    echo "alerts raised: ${v:-none}"
  else
    echo "height and health: $(unread "the node did not answer on port $port of this machine (stopped, broken, or another --http-port)")"
  fi

  echo
  echo "== settings (only these keys, only true, false or a number)"
  conf="$net_dir/config/config.toml"
  [ -f "$conf" ] || conf="$base/config/config.toml"
  if [ -r "$conf" ]; then
    while IFS= read -r line; do
      for k in prune_proofs mining_enabled grpc_enabled second_layer_grpc_enabled mempool_max_bytes; do
        [[ "$line" =~ ^[[:space:]]*$k[[:space:]]*=[[:space:]]*(true|false|[0-9]{1,10})[[:space:]]*$ ]] && echo "$k = ${BASH_REMATCH[1]}"
      done
    done < "$conf"
  else
    unread "no config.toml"
  fi

  local pre=' (WARN|ERROR) |Connectivity is |AGC_ALERT |Starting Minotari|Exiting with code'
  section "node log: base_layer (last lines)" "$net_dir/log/base_node/base_layer.log" node_log "$pre"
  section "node log: network (last lines)" "$net_dir/log/base_node/network.log" node_log "$pre"
  section "node log: other (last lines)" "$net_dir/log/base_node/other.log" node_log "$pre"
  section "miner output (--miner-log)" "$miner_log" miner_lines '.'
  section "wallet output (--wallet-log; the wallet keeps no log of its own)" "$wallet_log" wallet_lines '.'
  echo
  echo "== end of the report"
}

full="$(report)"
if [ "${#full}" -ge "$MAX_BYTES" ]; then
  full="${full:0:$((MAX_BYTES - 100))}"$'\n'"== the report was cut at its size limit"
fi
(set -o noclobber; printf '%s\n' "$full" > "$out") || { echo "agc-report: cannot write the output file" >&2; exit 1; }
echo "Written: $out"
echo "Nothing was sent. Read the file, then see docs/operations/report-a-problem.md for where it goes."
echo "A security problem is never an issue: use the private address in SECURITY.md."
