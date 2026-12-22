#!/usr/bin/env bash
# Story 2.8a (D-79): the harness for the sustained verification throughput run. ⛔ It asserts NO figure and compares
# against NO gate: the 381 payments/s gate belongs to Story 2.8, which is supervised.
#
#   bench_verify.sh --sustained --i-assert-machine-idle [--duration S] [--min-duration S] [--procs P]
#
# With no --cmd it runs the node's own verifier workload (node/base_layer/core/examples/agc_verify_load.rs): one honest
# payment taken from the committed corpus before the clock starts, then P workers each calling the node's real `PaymentValidator::validate` (the
# in-process PLONK verifier) for S seconds. --cmd 'WORKLOAD' swaps in any other run: it is started with BENCH_VERIFY_PROCS=P in its
# environment and must print, on exit, a line `payments_verified=<N>`. This script times it, reports N / wall seconds, and
# prints the machine class, core count, load average and commit BESIDE the figure, always.
#
# It REFUSES to report unless the caller asserts the machine is idle, and it watches the run: CPU burned by anything outside
# the workload's own process group and its descendants, on CPUs that can contend with it (D-133: --contention-cpus),
# sampled each second from /proc, above the threshold marks the run TAINTED, and a
# TAINTED figure is void, never averaged in. The watcher reads /proc in one pass a second, so it costs the run ~1% of a
# core, and its own process is not counted against the run.
# Exit: 0 reported | 3 refused | 4 TAINTED | 5 workload failed | 64 usage
set -euo pipefail

usage() {
  cat >&2 <<'USAGE'
usage: bench_verify.sh --sustained --i-assert-machine-idle [--duration S] [--cmd 'WORKLOAD'] [--min-duration S] [--procs P]
  --sustained               required: this harness only reports sustained runs
  --i-assert-machine-idle   required: you state that nothing else is using this machine. Without it, NO figure is reported
  --duration S              how long the built-in verifier workload runs (default 120); ignored with --cmd
  --cmd WORKLOAD            another workload instead; prints `payments_verified=<N>` when done; gets BENCH_VERIFY_PROCS=P
  --min-duration S          a run shorter than S seconds is a BURST and is labelled so (default 60)
  --procs P                 verifier processes (default: number of logical CPUs, as nproc counts them)
  --foreign-cpu-cores X     CPU (in cores) other processes may use before the run is TAINTED (default 0.15)
  --precheck-cores X        CPU other processes may use BEFORE the run starts (default: same as --foreign-cpu-cores)
  --contention-cpus LIST    the CPUs that count (D-133): a foreign process counts against the thresholds only if its
                            affinity can reach one of them (default: this script's affinity plus every SMT sibling; with
                            no taskset that is every CPU, i.e. machine-wide). Machine-wide foreign CPU is always printed
exit: 0 reported | 3 refused | 4 TAINTED | 5 workload failed | 64 usage
USAGE
  exit 64
}

[ "$#" -ge 1 ] || usage
SUSTAINED=0; IDLE=0; CMD=""; MIN=60; PROCS=""; THRESH="0.15"; PRE=""; DURATION=120; CONTEND=""
while [ "$#" -gt 0 ]; do
  case "$1" in
    --sustained) SUSTAINED=1; shift ;;
    --i-assert-machine-idle) IDLE=1; shift ;;
    --cmd) [ "$#" -ge 2 ] || usage; CMD="$2"; shift 2 ;;
    --duration) [ "$#" -ge 2 ] || usage; DURATION="$2"; shift 2 ;;
    --min-duration) [ "$#" -ge 2 ] || usage; MIN="$2"; shift 2 ;;
    --procs) [ "$#" -ge 2 ] || usage; PROCS="$2"; shift 2 ;;
    --foreign-cpu-cores) [ "$#" -ge 2 ] || usage; THRESH="$2"; shift 2 ;;
    --precheck-cores) [ "$#" -ge 2 ] || usage; PRE="$2"; shift 2 ;;
    --contention-cpus) [ "$#" -ge 2 ] || usage; CONTEND="$2"; shift 2 ;;
    *) usage ;;
  esac
done
[ "$SUSTAINED" -eq 1 ] || usage
isnum() { [[ "$1" =~ ^[0-9]+([.][0-9]+)?$ ]]; }
isnum "$MIN" || { echo "usage error: --min-duration must be a number, got '$MIN'" >&2; exit 64; }
[ -n "$PRE" ] || PRE="$THRESH"
isnum "$PRE" || { echo "usage error: --precheck-cores must be a number, got '$PRE'" >&2; exit 64; }
isnum "$THRESH" || { echo "usage error: --foreign-cpu-cores must be a number, got '$THRESH'" >&2; exit 64; }
[[ "$DURATION" =~ ^[0-9]+$ ]] && [ "$DURATION" -ge 1 ] || { echo "usage error: --duration must be an integer >= 1, got '$DURATION'" >&2; exit 64; }
if [ -n "$PROCS" ]; then
  [[ "$PROCS" =~ ^[0-9]+$ ]] && [ "$PROCS" -ge 1 ] || { echo "usage error: --procs must be an integer >= 1, got '$PROCS'" >&2; exit 64; }
fi
if [ -n "$CONTEND" ]; then
  [[ "$CONTEND" =~ ^[0-9]+(-[0-9]+)?(,[0-9]+(-[0-9]+)?)*$ ]] || { echo "usage error: --contention-cpus must be a CPU list like 0-3,6-9, got '$CONTEND'" >&2; exit 64; }
fi

if [ "$IDLE" -ne 1 ]; then
  echo "REFUSED: no idle assertion. A throughput figure from a contended machine is void (the 47/s error), so none is reported." >&2
  echo "         Stop everything else, then pass --i-assert-machine-idle." >&2
  exit 3
fi

HERE="$(cd "$(dirname "${BASH_SOURCE[0]}")" && pwd)"
NODE="$(cd "$HERE/.." && pwd)"
CORES="$(nproc)"
[ -n "$PROCS" ] || PROCS="$CORES"
# nproc counts logical CPUs. On an SMT machine that is twice the physical cores (the S-3 laptop: 4 cores, 8 threads), and
# a figure must never be quoted against the wrong one, so both are printed.
PHYS="$(lscpu -p=Core,Socket 2>/dev/null | grep -v '^#' | sort -u | wc -l)"; [ "${PHYS:-0}" -ge 1 ] || PHYS="unknown"
CPUS="$CORES logical CPUs ($PHYS physical cores)"
CLK="$(getconf CLK_TCK)"
CLASS="$(lscpu 2>/dev/null | sed -n 's/^Model name:[[:space:]]*//p' | head -1)"; [ -n "$CLASS" ] || CLASS="unknown CPU"
RAM_MIB="$(awk '/^MemTotal:/ {printf "%d", $2/1024}' /proc/meminfo)"
# D-57: a figure taken before the 2.6d cutover may not be banked, so every figure names the exact tree it measured.
COMMIT="$(git -C "$NODE" rev-parse HEAD 2>/dev/null || echo unknown)"
[ -z "$(git -C "$NODE" status --porcelain 2>/dev/null)" ] || COMMIT="$COMMIT+uncommitted-changes"
load() { cut -d' ' -f1-3 /proc/loadavg; }
# D-133: foreign CPU counts against the thresholds only where it can contend with the workload: on the CPUs this script
# (and so the workload) may run on, and on their SMT siblings, which share a physical core's execution units. A process
# whose affinity lies wholly elsewhere is printed (machine-wide) but does not taint. ⚠️ The shared L3 and memory bus are
# NOT isolated by this; bench/README.md says so beside every figure taken with a narrowed set.
cpulist() { tr ',' '\n' <<<"$1" | awk -F- 'NF { for (c = $1; c <= (NF > 1 ? $2 : $1); c++) print c }'; }
if [ -z "$CONTEND" ]; then
  CONTEND="$(for c in $(cpulist "$(awk '/^Cpus_allowed_list:/ { print $2 }' /proc/$$/status)"); do
      echo "$c"; cpulist "$(cat "/sys/devices/system/cpu/cpu$c/topology/thread_siblings_list" 2>/dev/null)"
    done | sort -un | paste -sd,)"
fi
CONTEND="$(cpulist "$CONTEND" | sort -un | paste -sd,)"
ONLINE="$(cpulist "$(cat /sys/devices/system/cpu/online)" | sort -un | paste -sd,)"
if [ "$CONTEND" = "$ONLINE" ]; then CSET="all CPUs (machine-wide)"; else CSET="CPUs $CONTEND of $ONLINE (D-133)"; fi
now() { date +%s.%N; }

# "pid pgrp cpu_ticks ppid" for every process, in ONE pass (one awk per process would itself burn most of a core).
# comm may hold spaces: each line is cut at its last ") ".
snapshot() {
  cat /proc/[0-9]*/stat 2>/dev/null \
    | awk '{ i = 0; s = $0; while ((j = index(s, ") ")) > 0) { i += j; s = substr(s, j + 1) } rest = substr($0, i + 2); split(rest, a, " "); print $1, a[3], a[12] + a[13], a[2] }' \
    || true
}
# Cores used by everything outside the workload (and other than this script, pid $$) between two snapshots (files $2
# then $3) taken $4 seconds apart. The workload is process group $1 AND every descendant of it: each verifier's `bb`
# child is deliberately in its OWN process group (`verifier.rs`, the_verifier_bb_child_is_in_its_own_process_group), so
# a group-only test counted every `bb` as foreign and TAINTED every built-in run (Story 2.8).
foreign_ticks() { # "pid ticks" for each foreign process that burned CPU between the two snapshots
  awk -v g="$1" -v self="$$" '
    function own(p,   n) { for (n = 0; n < 64 && p > 1 && (p in grp); n++) { if (grp[p] == g) return 1; p = par[p] } return 0 }
    NR==FNR { before[$1] = $3; next }
    { grp[$1] = $2; par[$1] = $4; now[$1] = $3 }
    END { for (p in now) if (p != self && (p in before) && now[p] > before[p] && !own(p)) print p, now[p] - before[p] }' "$2" "$3"
}
# "CONTENDING MACHINE": cores used by foreign processes whose affinity reaches the contention set, then by all of them.
# A process that exits before its affinity is read counts as contending (the conservative side).
foreign_cores() { # ticks-file seconds
  local pids
  pids="$(awk '{ printf "/proc/%s/status ", $1 }' "$1")"
  { [ -z "$pids" ] || grep -H '^Cpus_allowed_list:' $pids 2>/dev/null; } \
    | awk -v set="$CONTEND" -v clk="$CLK" -v dt="$2" -v tf="$1" '
      BEGIN { n = split(set, s, ","); for (i = 1; i <= n; i++) in_set[s[i]] = 1
              while ((getline line < tf) > 0) { split(line, f, " "); tick[f[1]] = f[2] } }
      { split($1, q, "/"); pid = q[3]; m = split($2, r, ","); hit = 0
        for (i = 1; i <= m && !hit; i++) { k = split(r[i], e, "-"); for (c = e[1]; c <= (k > 1 ? e[2] : e[1]); c++) if (c in in_set) { hit = 1; break } }
        if (!hit) away += tick[pid] }
      END { for (p in tick) all += tick[p]; d = (dt > 0 ? dt : 1)
            printf "%.2f %.2f", (all - away) / clk / d, all / clk / d }'
}
sample() { # pgrp -> "contending machine" cores used by foreign processes over ~1 second
  local t0 t1
  t0="$(now)"; snapshot >"$TMP/a"; sleep 1; snapshot >"$TMP/b"; t1="$(now)"
  foreign_ticks "$1" "$TMP/a" "$TMP/b" >"$TMP/f"
  foreign_cores "$TMP/f" "$(awk -v a="$t0" -v b="$t1" 'BEGIN { print b - a }')"
}

TMP="$(mktemp -d)"; WPID=""
# Whatever ends this script (exit, ^C, kill) also ends the workload's whole process group.
cleanup() {
  if [ -n "$WPID" ]; then kill -TERM -- "-$WPID" 2>/dev/null || true; sleep 0.2; kill -KILL -- "-$WPID" 2>/dev/null || true; fi
  rm -rf "$TMP"
}
trap cleanup EXIT
trap 'exit 130' INT
trap 'exit 143' TERM

if [ -z "$CMD" ]; then
  # The built-in workload: build it and prove its one payment BEFORE the idle check, so neither is on the clock or
  # mistaken for foreign load.
  if [ -z "${LIBRARY_PATH:-}" ] && [ -d "$HOME/miniconda3/lib" ]; then export LIBRARY_PATH="$HOME/miniconda3/lib"; fi
  echo "building the verifier workload (node/base_layer/core/examples/agc_verify_load.rs)..." >&2
  (cd "$NODE" && cargo build --release -q -p tari_core --example agc_verify_load) >&2 \
    || { echo "WORKLOAD FAILED: the verifier workload did not build; no figure." >&2; exit 5; }
  LOAD_BIN="$NODE/target/release/examples/agc_verify_load"
  echo "proving one honest payment for the workload (not timed)..." >&2
  "$LOAD_BIN" --prepare "$TMP/tx.bin" >&2 || { echo "WORKLOAD FAILED: could not prepare the payment; no figure." >&2; exit 5; }
  CMD="$(printf '%q --run %q --seconds %q' "$LOAD_BIN" "$TMP/tx.bin" "$DURATION")"
fi

# Idle for real? The assertion is the caller's, but a visibly busy machine voids the run before it starts.
read -r pre_cores pre_all <<<"$(sample -1)"
if awk -v x="$pre_cores" -v t="$PRE" 'BEGIN { exit !(x > t) }'; then
  echo "REFUSED: the machine is asserted idle but is using $pre_cores cores before the run starts (threshold $PRE)." >&2
  echo "         machine: $CLASS, $CPUS, load $(load); contention set: $CSET; machine-wide foreign: $pre_all cores" >&2
  exit 3
fi

LOAD_BEFORE="$(load)"
START="$(now)"
# The workload stamps its own end, so the figure's wall time is the workload's, not the end of the last sample.
BENCH_VERIFY_PROCS="$PROCS" setsid bash -c 'bash -c "$1"; rc=$?; date +%s.%N >"$2"; exit "$rc"' bench-workload "$CMD" "$TMP/end" \
  >"$TMP/out" 2>"$TMP/err" &
WPID=$!
TAINTED=0; WHY=""; PEAK="0.00"; PEAK_ALL="0.00"
while kill -0 "$WPID" 2>/dev/null; do
  read -r cores_used cores_all <<<"$(sample "$WPID")"
  if awk -v x="$cores_used" -v p="$PEAK" 'BEGIN { exit !(x > p) }'; then PEAK="$cores_used"; fi
  if awk -v x="$cores_all" -v p="$PEAK_ALL" 'BEGIN { exit !(x > p) }'; then PEAK_ALL="$cores_all"; fi
  if [ "$TAINTED" -eq 0 ] && awk -v x="$cores_used" -v t="$THRESH" 'BEGIN { exit !(x > t) }'; then
    TAINTED=1; WHY="other processes used $cores_used cores at +$(awk -v s="$START" -v n="$(now)" 'BEGIN { printf "%.0f", n - s }')s (threshold $THRESH)"
  fi
done
set +e; wait "$WPID"; RC=$?; set -e
END="$(cat "$TMP/end" 2>/dev/null || now)"
LOAD_AFTER="$(load)"
WALL="$(awk -v s="$START" -v e="$END" 'BEGIN { printf "%.2f", e - s }')"

CONDITIONS="machine: $CLASS | $CPUS | ${RAM_MIB} MiB RAM | verifier processes: $PROCS | duration: ${WALL}s | load avg before: $LOAD_BEFORE, after: $LOAD_AFTER | peak foreign CPU: $PEAK cores on the contention set, $PEAK_ALL machine-wide | contention set: $CSET | commit: $COMMIT"

if [ "$RC" -ne 0 ]; then
  echo "WORKLOAD FAILED (exit $RC); no figure. $CONDITIONS" >&2; tail -5 "$TMP/err" >&2; exit 5
fi
COUNT="$(grep -c '^payments_verified=' "$TMP/out" || true)"
if [ "$COUNT" -ne 1 ]; then
  echo "REFUSED: the workload printed $COUNT 'payments_verified=' lines, expected exactly one; no figure. $CONDITIONS" >&2; exit 5
fi
N="$(sed -n 's/^payments_verified=\([0-9][0-9]*\)$/\1/p' "$TMP/out")"
if [ -z "$N" ] || [ "$N" -eq 0 ]; then
  echo "REFUSED: 'payments_verified=' is missing a count or is zero; no figure. $CONDITIONS" >&2; exit 5
fi
if ! awk -v w="$WALL" 'BEGIN { exit !(w > 0) }'; then
  echo "REFUSED: zero elapsed time; no figure. $CONDITIONS" >&2; exit 5
fi
RATE="$(awk -v n="$N" -v w="$WALL" 'BEGIN { printf "%.1f", n / w }')"

if [ "$TAINTED" -eq 1 ]; then
  echo "TAINTED: $WHY. This run is VOID; discard it and re-run on a clean machine. It is never averaged in."
  echo "  (for the record only, NOT a measurement: $N payments in ${WALL}s = $RATE/s)"
  echo "  $CONDITIONS"
  exit 4
fi
KIND="SUSTAINED"
if awk -v w="$WALL" -v m="$MIN" 'BEGIN { exit !(w < m) }'; then KIND="BURST (shorter than ${MIN}s: not a gate figure)"; fi
echo "figure: $RATE payments/s  [$KIND]  ($N payments verified)"
echo "  $CONDITIONS"
