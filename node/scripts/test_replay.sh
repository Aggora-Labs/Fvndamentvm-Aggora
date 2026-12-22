#!/usr/bin/env bash
# Story 2.8a: tests for replay.sh and bench_verify.sh. Runs unattended and measures nothing: the bench_verify cases use a
# dummy workload and check only the harness's behaviour (refusal, conditions printed, TAINTED), never a figure.
#   node/scripts/test_replay.sh
set -uo pipefail
HERE="$(cd "$(dirname "${BASH_SOURCE[0]}")" && pwd)"
PLAN="$HERE/fixtures/plan_2000x4.bin"
SIM="$HERE/../../testnet/sim"
T="$(mktemp -d)"; trap 'rm -rf "$T"' EXIT
fail=0
check() { # name, ok(0/1)
  if [ "$2" -eq 0 ]; then echo "PASS  $1"; else echo "FAIL  $1"; fail=1; fi
}
run() { "$@" >"$T/out" 2>"$T/err"; echo $? >"$T/rc"; cat "$T/out" "$T/err" >"$T/all"; RC="$(cat "$T/rc")"; }

# replay against the simulator: agreement, exit 0
run "$HERE/replay.sh" "$PLAN" --compare "$SIM" --state-out "$T/s1"
check "replay agrees with the model and the simulator (exit 0)" $([ "$RC" -eq 0 ] && grep -q "identical to the unit" "$T/all"; echo $?)

# determinism: a second run gives byte-identical state
run "$HERE/replay.sh" "$PLAN" --state-out "$T/s2"
check "second replay: byte-identical final state" $(cmp -s "$T/s1" "$T/s2"; echo $?)
check "final state is 28,414 x 16 bytes" $([ "$(stat -c %s "$T/s1")" -eq 454624 ]; echo $?)

# the committed fixture is what the simulator makes today (built here, not left to an earlier case)
(cd "$SIM" && cargo build --release -q) >/dev/null 2>&1
run "$SIM/target/release/agc-testnet-sim" --wallets 2000 --epochs 4 --roster "$HERE/../../Resources/city-zone-roster.csv" --out "$T/p.bin"
check "the simulator regenerates the committed fixture byte for byte" $(cmp -s "$T/p.bin" "$PLAN"; echo $?)

# harness self-test flag out of range is a usage error, never a vacuous pass
run "$HERE/replay.sh" "$PLAN" --inject-node-skew 0
check "--inject-node-skew 0 is a usage error" $([ "$RC" -eq 64 ]; echo $?)
run "$HERE/replay.sh" "$PLAN" --inject-node-skew 99
check "--inject-node-skew past the last block is a usage error" $([ "$RC" -eq 64 ]; echo $?)
run "$HERE/replay.sh" "$PLAN" --bogus
check "unknown flag is a usage error" $([ "$RC" -eq 64 ]; echo $?)

# a node/model disagreement names the first divergent height
run "$HERE/replay.sh" "$PLAN" --inject-node-skew 3
check "divergence: non-zero exit naming height 3, model treated as correct" \
  $([ "$RC" -eq 1 ] && grep -q "DIVERGENCE at height 3" "$T/all" && grep -q "treated as correct" "$T/all"; echo $?)

# truncated / corrupt / foreign plans are refused with a named reason, never partially replayed
head -c 50000 "$PLAN" >"$T/trunc.bin"
run "$HERE/replay.sh" "$T/trunc.bin" --state-out "$T/s3"
check "truncated plan: refused (exit 2), named as truncated, no state written" \
  $([ "$RC" -eq 2 ] && grep -q "REFUSED: truncated" "$T/all" && [ ! -e "$T/s3" ]; echo $?)
cp "$PLAN" "$T/corrupt.bin"
orig="$(dd if="$PLAN" bs=1 skip=100 count=1 2>/dev/null | od -An -tu1 | tr -d ' ')"
printf "$(printf '\\%03o' $(( orig ^ 255 )))" | dd of="$T/corrupt.bin" bs=1 seek=100 conv=notrunc 2>/dev/null
check "the corrupt-byte case really changed a byte" $(cmp -s "$PLAN" "$T/corrupt.bin"; [ $? -eq 1 ]; echo $?)
run "$HERE/replay.sh" "$T/corrupt.bin" --state-out "$T/s4"
check "corrupt plan: refused (exit 2), checksum named" $([ "$RC" -eq 2 ] && grep -q "REFUSED: corrupt: checksum mismatch" "$T/all" && [ ! -e "$T/s4" ]; echo $?)

# every structural refusal behind a valid checksum (unreachable from a damaged file, so built and re-signed in Rust)
run sh -c "cd '$HERE/..' && cargo test --release -q -p tari_core --example agc_replay"
check "agc_replay's structural refusals (cargo test --example agc_replay)" $([ "$RC" -eq 0 ] && grep -q "test result: ok. 3 passed" "$T/all"; echo $?)

# a well-formed plan the simulator in --compare does not make (here: another roster's weights) is REFUSED, never blamed
# on the node as a divergence
awk -F, -v OFS=, 'NR == 2 { $7 = $7 * 1000 } { print }' "$HERE/../../Resources/city-zone-roster.csv" >"$T/roster.csv"
run "$SIM/target/release/agc-testnet-sim" --wallets 2000 --epochs 4 --roster "$T/roster.csv" --out "$T/other.bin"
check "the other-roster plan differs from the fixture" $(cmp -s "$T/other.bin" "$PLAN"; [ $? -eq 1 ]; echo $?)
run "$HERE/replay.sh" "$T/other.bin" --compare "$SIM"
check "a plan the simulator does not make: refused (exit 2), not a divergence" \
  $([ "$RC" -eq 2 ] && grep -q "is not the plan the simulator" "$T/all" && ! grep -q DIVERGENCE "$T/all"; echo $?)

# the node-vs-simulator comparison really compares: one unit off in the simulator's dump is a named divergence
DRIVER="$HERE/../target/release/examples/agc_replay"
run "$SIM/target/release/agc-testnet-sim" 2000 4 1 --roster "$HERE/../../Resources/city-zone-roster.csv" --dump "$T/sim.csv"
awk -F, -v OFS=, '{ if (!done && NR > 1 && $NF > 0) { $NF = $NF + 1; done = 1 } print }' "$T/sim.csv" >"$T/sim_off.csv"
check "the edited simulator dump differs by one row" $([ "$(diff "$T/sim.csv" "$T/sim_off.csv" | grep -c '^>')" -eq 1 ]; echo $?)
run "$DRIVER" "$PLAN" --expect-csv "$T/sim.csv"
check "driver: an untouched simulator dump agrees" $([ "$RC" -eq 0 ] && grep -q "identical to the unit" "$T/all"; echo $?)
tail -n +2 "$T/sim.csv" >"$T/sim_nohdr.csv"
run "$DRIVER" "$PLAN" --expect-csv "$T/sim_nohdr.csv"
check "driver: a simulator dump without its header is a HARNESS ERROR (exit 3), not a refused plan" \
  $([ "$RC" -eq 3 ] && grep -q "HARNESS ERROR" "$T/all" && ! grep -q REFUSED "$T/all"; echo $?)
run "$DRIVER" "$PLAN" --state-out "$T/no/such/dir/s"
check "driver: an unwritable --state-out is a HARNESS ERROR (exit 3)" $([ "$RC" -eq 3 ] && grep -q "HARNESS ERROR: cannot write" "$T/all"; echo $?)
run "$DRIVER" "$PLAN" --expect-csv "$T/sim_off.csv" --state-out "$T/s5"
check "driver: a one-unit simulator difference is a named divergence (exit 1), no state written" \
  $([ "$RC" -eq 1 ] && grep -q "DIVERGENCE from the simulator: city .* (difference 1)" "$T/all" && [ ! -e "$T/s5" ]; echo $?)
echo "not a plan at all" >"$T/junk.bin"
run "$HERE/replay.sh" "$T/junk.bin"
check "junk file: refused (exit 2), bad magic named" $([ "$RC" -eq 2 ] && grep -q "bad magic" "$T/all"; echo $?)

# usage
run "$HERE/replay.sh";            check "replay.sh with no arguments: usage, non-zero" $([ "$RC" -ne 0 ] && grep -q usage "$T/all"; echo $?)
run "$HERE/replay.sh" --help;     check "replay.sh --help: usage, non-zero" $([ "$RC" -ne 0 ] && grep -q usage "$T/all"; echo $?)
run "$HERE/bench_verify.sh";      check "bench_verify.sh with no arguments: usage, non-zero" $([ "$RC" -ne 0 ] && grep -q usage "$T/all"; echo $?)

# bench_verify: no idle assertion, no figure
run "$HERE/bench_verify.sh" --sustained --cmd 'echo payments_verified=100'
check "bench_verify --sustained without the idle assertion: refused, no figure" \
  $([ "$RC" -eq 3 ] && ! grep -q "figure:" "$T/all" && grep -q "REFUSED" "$T/all"; echo $?)

# bench_verify: dummy workload, conditions printed beside the figure (harness behaviour only)
run "$HERE/bench_verify.sh" --sustained --i-assert-machine-idle --min-duration 1 --foreign-cpu-cores 1000 \
    --cmd 'sleep 2; echo payments_verified=100'
check "bench_verify reports with machine class, cores, load and commit beside it" \
  $([ "$RC" -eq 0 ] && grep -q "figure:" "$T/all" && grep -q "logical CPUs ([0-9]* physical cores)" "$T/all" && grep -q "load avg" "$T/all" && grep -q "machine:" "$T/all" \
    && grep -q "commit: [0-9a-f]\{40\}" "$T/all"; echo $?)
# the harness's own arithmetic (not a measurement): 100 payments over the workload's ~2 s is 40-55/s, labelled SUSTAINED
rate="$(sed -n 's/^figure: \([0-9.]*\) payments\/s .*/\1/p' "$T/all")"
check "the figure is N / the workload's wall time, and a long-enough run is SUSTAINED" \
  $([ -n "$rate" ] && awk -v r="$rate" 'BEGIN { exit !(r >= 40 && r <= 55) }' && grep -q "\[SUSTAINED\]" "$T/all" && ! grep -q BURST "$T/all"; echo $?)
run "$HERE/bench_verify.sh" --sustained --i-assert-machine-idle --min-duration 600 --foreign-cpu-cores 1000 \
    --cmd 'sleep 2; echo payments_verified=100'
check "a short run is labelled BURST" $([ "$RC" -eq 0 ] && grep -q "BURST" "$T/all"; echo $?)

# bench_verify: load that appears mid-run marks the run TAINTED. One foreign burner (its own process group) against a
# 0.5-core threshold; the pre-start check is widened so a busy machine cannot refuse the run: it is tainted either way.
run "$HERE/bench_verify.sh" --sustained --i-assert-machine-idle --min-duration 1 --foreign-cpu-cores 0.5 --precheck-cores 1000 \
    --cmd "(setsid sh -c 'timeout 4 sh -c \"while :; do :; done\"' &); sleep 3; echo payments_verified=100"
check "load rising mid-run: TAINTED, exit 4, figure void" $([ "$RC" -eq 4 ] && grep -q "TAINTED" "$T/all" && ! grep -q "^figure:" "$T/all"; echo $?)

# bench_verify: the workload's OWN CPU (its whole process group, children included) is never foreign load. Without this,
# every real run, P verifiers at a full core each, would TAINT itself. The burners are fork-free bash loops: `timeout`
# would move them into a process group of their own, which is exactly what the TAINTED case above uses to look foreign.
# The threshold, 1.5 cores, sits below the two cores the workload burns (so a broken exclusion TAINTS) and above the
# background a working machine carries (so the case does not flake).
burn='bash -c "SECONDS=0; while [ \$SECONDS -lt 3 ]; do :; done"'
run "$HERE/bench_verify.sh" --sustained --i-assert-machine-idle --min-duration 1 --foreign-cpu-cores 1.5 --precheck-cores 1000 \
    --cmd "$burn & $burn; wait; echo payments_verified=100"
check "a workload burning two cores in its own group: not TAINTED, figure reported" \
  $([ "$RC" -eq 0 ] && grep -q "^figure:" "$T/all" && ! grep -q TAINTED "$T/all"; echo $?)

# bench_verify, D-133: foreign CPU counts only where it can contend with the workload. A foreign burner pinned OFF the
# contention set does not taint; the SAME burner pinned ON it does (the pair is the argument: without the second case the
# first is just a looser threshold). Both are printed machine-wide either way. Needs two CPUs.
if [ "$(nproc)" -ge 2 ]; then
  pinned_burn() { echo "(setsid taskset -c $1 sh -c 'timeout 4 sh -c \"while :; do :; done\"' &); sleep 3; echo payments_verified=100"; }
  run "$HERE/bench_verify.sh" --sustained --i-assert-machine-idle --min-duration 1 --foreign-cpu-cores 0.5 --precheck-cores 1000 \
      --contention-cpus 0 --cmd "$(pinned_burn 1)"
  check "D-133: a foreign burner pinned off the contention set: not TAINTED, machine-wide peak still printed" \
    $([ "$RC" -eq 0 ] && grep -q "^figure:" "$T/all" && grep -q "contention set: CPUs 0 of" "$T/all" \
      && grep -Eq "[0-9.]+ machine-wide" "$T/all"; echo $?)
  run "$HERE/bench_verify.sh" --sustained --i-assert-machine-idle --min-duration 1 --foreign-cpu-cores 0.5 --precheck-cores 1000 \
      --contention-cpus 0 --cmd "$(pinned_burn 0)"
  check "D-133: the same burner pinned ON the contention set: TAINTED, exit 4" \
    $([ "$RC" -eq 4 ] && grep -q "TAINTED" "$T/all" && ! grep -q "^figure:" "$T/all"; echo $?)
  run taskset -c 0 "$HERE/bench_verify.sh" --sustained --i-assert-machine-idle --min-duration 600 --foreign-cpu-cores 1000 \
      --cmd 'echo payments_verified=100'
  check "D-133: under taskset the default contention set is the affinity plus its SMT siblings" \
    $([ "$RC" -eq 0 ] && grep -q "contention set: CPUs $(cpus=$(cat /sys/devices/system/cpu/cpu0/topology/thread_siblings_list 2>/dev/null || echo 0); echo "$cpus") of" "$T/all"; echo $?)
fi
run "$HERE/bench_verify.sh" --sustained --i-assert-machine-idle --cmd 'true' --contention-cpus 'a-b'
check "--contention-cpus a-b is a usage error" $([ "$RC" -eq 64 ]; echo $?)

# bench_verify: a machine visibly busy BEFORE the run is refused; the pre-check is not decoration
timeout 8 sh -c 'while :; do :; done' &
burner=$!
sleep 1
run "$HERE/bench_verify.sh" --sustained --i-assert-machine-idle --precheck-cores 0.5 --foreign-cpu-cores 1000 --cmd 'echo payments_verified=100'
kill "$burner" 2>/dev/null; wait "$burner" 2>/dev/null
check "busy before the run: refused (exit 3), no figure" \
  $([ "$RC" -eq 3 ] && grep -q "before the run starts" "$T/all" && ! grep -q "^figure:" "$T/all"; echo $?)

# bench_verify's own workload: the node's PaymentValidator on a real proof, end to end. A short, unrecorded BURST on
# whatever machine runs the tests: it checks only that the workload runs and is counted, never the number.
run "$HERE/bench_verify.sh" --sustained --i-assert-machine-idle --precheck-cores 1000 --foreign-cpu-cores 1000 \
    --procs 1 --duration 3 --min-duration 600
check "built-in verifier workload: runs, counts accepted payments, labelled BURST" \
  $([ "$RC" -eq 0 ] && grep -q "^figure: .*\[BURST" "$T/all" && grep -q "verifier processes: 1" "$T/all" \
    && ! grep -q "(0 payments verified)" "$T/all"; echo $?)
run "$HERE/bench_verify.sh" --sustained --i-assert-machine-idle --duration 0
check "--duration 0 is a usage error" $([ "$RC" -eq 64 ]; echo $?)

# bench_verify: bad workload output and bad numbers never yield a figure
run "$HERE/bench_verify.sh" --sustained --i-assert-machine-idle --precheck-cores 1000 --foreign-cpu-cores 1000 --cmd 'echo payments_verified=0'
check "payments_verified=0: refused" $([ "$RC" -eq 5 ] && ! grep -q "^figure:" "$T/all"; echo $?)
run "$HERE/bench_verify.sh" --sustained --i-assert-machine-idle --precheck-cores 1000 --foreign-cpu-cores 1000 --cmd 'echo payments_verified=5; echo payments_verified=6'
check "two payments_verified lines: refused" $([ "$RC" -eq 5 ] && ! grep -q "^figure:" "$T/all"; echo $?)
run "$HERE/bench_verify.sh" --sustained --i-assert-machine-idle --cmd 'true' --procs 0
check "--procs 0 is a usage error" $([ "$RC" -eq 64 ]; echo $?)
run "$HERE/bench_verify.sh" --sustained --i-assert-machine-idle --cmd 'true' --min-duration abc
check "--min-duration abc is a usage error" $([ "$RC" -eq 64 ]; echo $?)

# no temp directory is left behind by a --compare run
# (a private TMPDIR, so another process's temp dirs can neither hide a leak nor fake one)
mkdir "$T/tmpd"
TMPDIR="$T/tmpd" run "$HERE/replay.sh" "$PLAN" --compare "$SIM"
check "replay.sh --compare agrees and leaves no temp dir" $([ "$RC" -eq 0 ] && [ -z "$(ls -A "$T/tmpd")" ]; echo $?)

exit "$fail"
