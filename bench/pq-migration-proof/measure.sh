#!/usr/bin/env bash
# [RESEARCH-GRADE] Story 24.2. Usage: ./measure.sh <a|a-nozk|b> [runs, default 3]
# Runs one candidate `runs` times on all cores and `runs` times pinned to one core, under /usr/bin/time -v.
# Raw output goes to results/<host>-<candidate>.txt; the summary (median, min, max) is printed and appended to it.
set -euo pipefail
cd "$(dirname "$0")"
cand=${1:?usage: ./measure.sh <a|a-nozk|b> [runs]}
runs=${2:-3}
[[ $runs =~ ^[1-9][0-9]*$ ]] || { echo 'runs must be a positive integer' >&2; exit 2; }
# The measured binary is the one .cargo/config.toml describes: an inherited flag or target directory would change it.
unset RUSTFLAGS CARGO_ENCODED_RUSTFLAGS CARGO_BUILD_RUSTFLAGS CARGO_BUILD_TARGET RAYON_NUM_THREADS
export CARGO_TARGET_DIR="$PWD/target"
cargo build --release --locked
bin=target/release/pqmp
final="results/$(hostname)-$cand.txt"
tmp=$(mktemp)
out="$tmp.out" # moved over the committed file only when every run has succeeded
trap 'rm -f "$tmp" "$tmp".*' EXIT

sources=$(cat Cargo.toml Cargo.lock .cargo/config.toml src/*.rs src/a/*.rs src/b/*.rs ../../poseidon2/src/lib.rs ../../poseidon2/src/constants.rs | sha256sum | cut -c1-16)
{
  echo "[RESEARCH-GRADE] Story 24.2 raw measurements, candidate $cand"
  echo "date=$(date -u +%Y-%m-%dT%H:%MZ) commit=$(git rev-parse --short HEAD) sources_sha256=$sources"
  echo "cpu=$(grep -m1 'model name' /proc/cpuinfo | cut -d: -f2- | sed 's/^ //')"
  echo "logical_cpus=$(nproc) mem_total_kb=$(awk '/MemTotal/{print $2}' /proc/meminfo) loadavg_before=$(cut -d' ' -f1-3 /proc/loadavg)"
  echo "rustc=$(rustc --version)"
} > "$out"

field() { sed -n "s/.*\b$1=\([0-9.]*\).*/\1/p" "$2" | head -1; }

for mode in all-cores one-core; do
  : > "$tmp.$mode"
  for i in $(seq "$runs"); do
    if [ "$mode" = one-core ]; then
      RAYON_NUM_THREADS=1 /usr/bin/time -v -o "$tmp.time" taskset -c 0 "$bin" "$cand" > "$tmp"
      threads=1
    else
      /usr/bin/time -v -o "$tmp.time" "$bin" "$cand" > "$tmp"
      threads=$(nproc)
    fi
    rss=$(awk -F': ' '/Maximum resident set size/{print $2}' "$tmp.time")
    trace=$(field trace_ms "$tmp"); prove=$(field prove_ms "$tmp"); setup=$(field setup_ms "$tmp")
    bytes=$(field proof_bytes "$tmp"); verify=$(field verify_ms_median "$tmp")
    for v in "$rss" "$trace" "$prove" "$setup" "$bytes" "$verify"; do
      [ -n "$v" ] || { echo "a measured field is missing ($mode run $i)" >&2; exit 1; }
    done
    total=$(awk -v a="$trace" -v b="$prove" 'BEGIN{printf "%.1f", a+b}')
    echo "run mode=$mode i=$i threads=$threads setup_ms=$setup trace_ms=$trace prove_ms=$prove trace_plus_prove_ms=$total verify_ms=$verify proof_bytes=$bytes peak_rss_kb=$rss" | tee -a "$tmp.$mode" >> "$out"
  done
done
grep -v '_ms\|proof_bytes\|candidate=' "$tmp" >> "$out"

summary() { # mode key
  sed -n "s/.*\b$2=\([0-9.]*\).*/\1/p" "$tmp.$1" | sort -g |
    awk '{v[NR]=$1} END{m=(NR%2)?v[(NR+1)/2]:(v[NR/2]+v[NR/2+1])/2; printf "median=%s min=%s max=%s", m, v[1], v[NR]}'
}
for mode in all-cores one-core; do
  for key in setup_ms trace_plus_prove_ms verify_ms proof_bytes peak_rss_kb; do
    echo "summary mode=$mode $key $(summary $mode $key)" >> "$out"
  done
done
echo "loadavg_after=$(cut -d' ' -f1-3 /proc/loadavg)" >> "$out"
cp "$out" "$final"
cat "$final"
