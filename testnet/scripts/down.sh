#!/usr/bin/env bash
# Stop the Story 4.1 private network: ask every agc_node to quit cleanly (Ctrl-C into its command shell), then
# stop whatever is left and close the tmux session. Chain data stays under testnet/run/ until the next up.sh.
#   testnet/scripts/down.sh [--quiet | --mode addr]
source "$(dirname "${BASH_SOURCE[0]}")/lib.sh"
# Story 20.7: `down.sh --mode addr` stops the container network of `up.sh --mode addr` (and nothing else); without it nothing below changes.
if [ "${1:-}" = --mode ]; then
  [ $# -eq 2 ] && [ "${2:-}" = addr ] || die "usage: down.sh --mode addr (loopback is the default: down.sh with no option)"
  exec python3 "$SCRIPTS/addr_net.py" down
fi
QUIET=0; [ "${1:-}" = --quiet ] && QUIET=1
log() { [ "$QUIET" = 1 ] || say "$@"; }

# Story 4.8 T2: a two-host network (up.sh --host-plan) also stops the OTHER hosts' halves. Only the host up.sh ran on carries hostplan.coordinator,
# so a remote half's own down.sh stops that host alone. Best effort: a host that cannot be reached is named, never fatal.
if [ -f "$RUN/hostplan.coordinator" ] && [ -f "$RUN/hostplan.json" ]; then
  while IFS=$'\t' read -r h sshname repo hrun; do
    [ -n "$h" ] || continue
    if ssh -o BatchMode=yes -o ConnectTimeout=10 "$sshname" "cd $(printf %q "$repo") && AGC_TESTNET_RUN=$(printf %q "$hrun") AGC_TESTNET_SESSION=$(printf %q "$SESSION") testnet/scripts/down.sh --quiet"; then
      log "host $h stopped"
    else
      echo "WARNING: could not stop the network on host $h ($sshname): stop it there by hand (testnet/scripts/down.sh)" >&2
    fi
  done < <(python3 "$SCRIPTS/hostplan.py" derive "$RUN/hostplan.json" | jq -r '.hosts[] | select(.local | not) | [.name, .ssh, .repo, .run] | @tsv')
fi

if ! tmux_session_exists; then log "no tmux session $SESSION: nothing to stop"; exit 0; fi

pids=()
while read -r win pid; do
  case "$win" in node*|proxy*|monerod) pids+=("$pid") ;; esac
done < <(tmux list-windows -t "$SESSION_T" -F '#{window_name} #{pane_pid}')

# Node: Ctrl-C once enters the command shell (from the status view), twice more asks to leave; extra keys to a
# closed window are harmless. Proxies and monerod just get SIGINT.
while read -r win; do
  case "$win" in
    node*) for _ in 1 2 3; do tmux send-keys -t "$(wtarget "$win")" C-c 2>/dev/null || true; sleep 0.3; done ;;
    proxy*|monerod) tmux send-keys -t "$(wtarget "$win")" C-c 2>/dev/null || true ;;
  esac
done < <(tmux list-windows -t "$SESSION_T" -F '#{window_name}')

# The pids were read from tmux above. Only signal one that still is a network process: a pid can be reused, and the
# panes exec their program (agc_node, the proxy, monerod), so `comm` says what it is. Not `bash`: a reused pid is as likely
# to be one of the user's shells, and the pane's own bash only lives until its exec (kill-session below ends it anyway).
ours() { local c; c="$(cat "/proc/$1/comm" 2>/dev/null)" || return 1; case "$c" in agc_node*|minotari_merge*|monerod*) return 0 ;; esac; return 1; }
alive() { local p; for p in "${pids[@]}"; do ours "$p" && kill -0 "$p" 2>/dev/null && return 0; done; return 1; }
t=0; while alive && [ "$t" -lt 20 ]; do sleep 1; t=$((t + 1)); done
if alive; then
  log "some processes ignored Ctrl-C after 20 s: sending SIGTERM"
  for p in "${pids[@]}"; do if ours "$p"; then kill "$p" 2>/dev/null || true; fi; done
  t=0; while alive && [ "$t" -lt 10 ]; do sleep 1; t=$((t + 1)); done
  for p in "${pids[@]}"; do if ours "$p"; then kill -9 "$p" 2>/dev/null || true; fi; done
fi
tmux kill-session -t "$SESSION_T" 2>/dev/null || true
log "private network stopped (state kept under $RUN)"
