#!/bin/bash
# Story 16.13 (T6): run every libFuzzer target for a number of seconds, with the bounds of the story, and append one row per target to
# testnet/results/story-16-13/fuzz-runs.md. Exits non-zero on any crash, timeout, out-of-memory or missing tool.
#
#   bash fuzz/run.sh [seconds|tsv] [target ...]
#
#   seconds   how long EACH target runs (default 300). `tsv` runs each for the minutes its row of fuzz/targets.tsv names (the story's own run: 30 or 10).
#   FUZZ_JOBS=N          run N targets at a time (default 1; the CPU-seconds recorded are per target either way)
#   FUZZ_RECORD=path     where the rows go (default testnet/results/story-16-13/fuzz-runs.md)
#   FUZZ_NO_BUILD=1      do not rebuild (the targets are already built)
#   FUZZ_CORPUS_ROOT=dir / FUZZ_ARTIFACT_ROOT=dir   Story 16.34 (the night tier): grow the corpus in <dir>/<target>/ and save a crash under <dir>/<target>/, instead of the
#                        tracked fuzz/fuzz/corpus and fuzz/fuzz/artifacts, so a night never changes the tracked tree (the generated seeds stay fuzz/seeds, read-only)
#
# Bounds, for EVERY target: -max_len from targets.tsv (the largest legal input; the 2^26 B block ceiling is not fuzzed by length: fuzz/tests/lying_lengths.rs),
# -rss_limit_mb=2048, -timeout=10 (a decoder that takes seconds on kilobytes is a finding: I-10). The corpus libFuzzer grows is fuzz/fuzz/corpus/<target>/, the
# generated seeds fuzz/seeds/<target>/ are read-only, a crash is saved under fuzz/fuzz/artifacts/<target>/ (named crash-<sha1>, timeout-<sha1>, oom-<sha1>).
# ⚠️ A clean run is evidence about the inputs tried, not proof of robustness (I-9, `[CANDIDATE]`).
set -u
HERE="$(cd "$(dirname "$0")" && pwd)"
ROOT="$(dirname "$HERE")"
source "$ROOT/toolchain/pins.env"
TOOL="$FUZZ_NIGHTLY"
WANT="${1:-300}"
shift || true
RECORD="${FUZZ_RECORD:-$ROOT/testnet/results/story-16-13/fuzz-runs.md}"
JOBS="${FUZZ_JOBS:-1}"
trap 'rm -f "$RECORD.lock"' EXIT

die() { echo "fuzz/run.sh: $*" >&2; exit 2; }
case "$WANT" in tsv) ;; ''|*[!0-9]*|0) die "seconds must be a positive integer or the word tsv (got '$WANT')" ;; esac
case "$JOBS" in ''|*[!0-9]*|0) die "FUZZ_JOBS must be a positive integer (got '$JOBS')" ;; esac
command -v cargo-fuzz >/dev/null 2>&1 || die "cargo-fuzz is not installed. Install it with: cargo install cargo-fuzz --version $FUZZ_CARGO_FUZZ_VERSION --locked"
HAVE="$(cargo fuzz --version 2>/dev/null | awk '{print $2}')"
[ "$HAVE" = "$FUZZ_CARGO_FUZZ_VERSION" ] || die "cargo-fuzz $FUZZ_CARGO_FUZZ_VERSION is pinned (toolchain/pins.env), found '${HAVE:-none}'. Install it with: cargo install cargo-fuzz --version $FUZZ_CARGO_FUZZ_VERSION --locked --force"
rustc +"$TOOL" --version >/dev/null 2>&1 || die "the pinned fuzz nightly $TOOL is not installed. Install it with: rustup toolchain install $TOOL --profile minimal"
NIGHTLY_RUSTC="$(rustc +"$TOOL" --version)"

# The targets of the table (comments and blank lines skipped): name, max_len, minutes.
mapfile -t ROWS < <(grep -v '^#' "$HERE/targets.tsv" | grep -v '^[[:space:]]*$')
if [ "$#" -gt 0 ]; then
  FILTERED=()
  for r in "${ROWS[@]}"; do for t in "$@"; do [ "${r%%$'\t'*}" = "$t" ] && FILTERED+=("$r"); done; done
  [ "$(printf '%s\n' "$@" | sort -u | wc -l)" -eq "$#" ] || die "a target is named twice"
  [ "${#FILTERED[@]}" -eq "$#" ] || die "a named target is not in fuzz/targets.tsv"
  ROWS=("${FILTERED[@]}")
fi

if [ -z "${FUZZ_NO_BUILD:-}" ]; then
  # DW-1568 (RUSTSEC-2026-0620): on NIGHTLY, curve25519-dalek 4.1.3 takes its faulty AVX-512 backend on a CPU that has it. Force `serial`; cargo-fuzz appends
  # RUSTFLAGS to its own. CARGO_ENCODED_RUSTFLAGS would take precedence over RUSTFLAGS, so it is unset. fuzz/tests/structure.rs keeps this line here.
  unset CARGO_ENCODED_RUSTFLAGS
  export RUSTFLAGS="${RUSTFLAGS:-} --cfg curve25519_dalek_backend=\"serial\""
  (cd "$HERE/fuzz" && cargo +"$TOOL" fuzz build) || die "cargo fuzz build failed"
fi
BIN_DIR="$HERE/fuzz/target/x86_64-unknown-linux-gnu/release"

mkdir -p "$(dirname "$RECORD")"
if [ ! -f "$RECORD" ]; then
  {
    echo "# Story 16.13: fuzz runs"
    echo
    echo "One row per target per run of \`fuzz/run.sh\` (the harness is cargo-fuzz / libFuzzer; the checks are \`fuzz/src/checks.rs\`). 'seconds' is the wall time the target ran, which is its CPU time (one libFuzzer process on one core)."
    echo "⚠️ A clean run is evidence about the inputs tried, not proof that a decoder is robust (I-9; \`[CANDIDATE]\`)."
    echo
    echo "| target | date (UTC) | seconds | executions | final coverage (cov / features) | corpus (files / bytes) | exit | nightly | cargo-fuzz |"
    echo "|---|---|---|---|---|---|---|---|---|"
  } > "$RECORD"
fi

run_one() {
  local row="$1"
  local name max_len minutes secs bin corpus seeds art log rc execs cov corp
  IFS=$'\t' read -r name max_len minutes _ <<< "$row"
  if [ "$WANT" = "tsv" ]; then secs=$((minutes * 60)); else secs="$WANT"; fi
  bin="$BIN_DIR/$name"
  [ -x "$bin" ] || { echo "fuzz/run.sh: $bin is not built" >&2; return 2; }
  corpus="${FUZZ_CORPUS_ROOT:-$HERE/fuzz/corpus}/$name"; seeds="$HERE/seeds/$name"; art="${FUZZ_ARTIFACT_ROOT:-$HERE/fuzz/artifacts}/$name"
  mkdir -p "$corpus" "$art" "$seeds"
  log="$(mktemp)"
  local t0=$SECONDS
  "$bin" "$corpus" "$seeds" -max_len="$max_len" -rss_limit_mb=2048 -timeout=10 -max_total_time="$secs" -artifact_prefix="$art/" -print_final_stats=1 > "$log" 2>&1
  rc=$?
  local took=$((SECONDS - t0))
  execs="$(sed -n 's/^stat::number_of_executed_units: *//p' "$log" | tail -1)"
  [ -n "$execs" ] || execs="$(sed -n 's/^Done \([0-9]*\) runs.*/\1/p' "$log" | tail -1)"
  cov="$(grep -E '^#[0-9]+.*(DONE|pulse|NEW|REDUCE)' "$log" | tail -1 | sed -n 's/.*cov: \([0-9]*\) ft: \([0-9]*\).*/\1 \/ \2/p')"
  corp="$(find "$corpus" -type f | wc -l) / $(du -sb "$corpus" | cut -f1)"
  (
    flock 9
    echo "| $name | $(date -u +%Y-%m-%dT%H:%MZ) | $took | ${execs:-?} | ${cov:-?} | $corp | $rc | $NIGHTLY_RUSTC | cargo-fuzz $HAVE |" >> "$RECORD"
  ) 9>>"$RECORD.lock"
  if [ "$rc" -ne 0 ]; then
    echo "FUZZ FAILURE in $name (exit $rc); input saved under $art/ ; log tail:" >&2
    tail -25 "$log" >&2
  else
    echo "ok  $name  ${took}s  execs=${execs:-?}  cov/ft=${cov:-?}"
  fi
  rm -f "$log"
  return "$rc"
}
export -f run_one
export HERE BIN_DIR WANT RECORD NIGHTLY_RUSTC HAVE FUZZ_CORPUS_ROOT FUZZ_ARTIFACT_ROOT

FAIL=0
if [ "$JOBS" -le 1 ]; then
  for r in "${ROWS[@]}"; do run_one "$r" || FAIL=1; done
else
  printf '%s\0' "${ROWS[@]}" | xargs -0 -P "$JOBS" -I{} bash -c 'run_one "$1"' _ {} || FAIL=1
fi
[ "$FAIL" -eq 0 ] || { echo "fuzz/run.sh: at least one target failed" >&2; exit 1; }
echo "fuzz/run.sh: every target ran clean for the time given (evidence, not proof: I-9)"
