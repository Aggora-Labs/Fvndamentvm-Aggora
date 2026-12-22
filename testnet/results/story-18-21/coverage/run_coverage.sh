#!/usr/bin/env bash
# Story 18.21 criterion 13: LINE coverage of plonk-verifier/src under its whole test suite, with the toolchain's own instrumentation
# (-C instrument-coverage, llvm-profdata and llvm-cov of the llvm-tools component). No dependency is added to the crate. Writes summary.txt and
# uncovered.txt beside this script. A missing prerequisite FAILS naming the command that provides it (R5).
#
# Prerequisites (each checked below, exit 2 if missing):
#   - the llvm-tools component:     rustup component add llvm-tools
#   - Story 18.20's honest corpus:  AGC_HONEST_DIR=<dir> holding honest-one.tsv and honest-two.tsv (2,500 proofs). Without it
#     story_18_21_no_honest_proof_is_refused_and_none_carries_the_identity fails BY DESIGN and the suite would stop before any profile is merged.
#     Make it with Story 18.20's real-prover leg (spec-18-20 T10; the command is HONEST_COMMAND in plonk-verifier/tests/story_18_21_support/mod.rs).
#   - Go (the live oracle of the generated differential and of the reference test's failure report): ~/toolchains/go/bin/go or AGC_GO.
#   - python3 (the reference verifier). The reference test is the LONG part: its pure-Python pairing takes seconds a proof over about 1,300 cases
#     (the corpora, 87 forgeries, the legal-encoding rows and the sample of 1,000), so expect an hour or more; set AGC_REF_SAMPLE lower for a quick look
#     (the test then writes no criterion-3 record and says so).
#
# BRANCH coverage: llvm-cov reports branches only for a build with `-Z coverage-options=branch`, which is a NIGHTLY flag. On the pinned stable toolchain this
# script measures LINES and REGIONS only, and summary.txt carries no branch figure. Criterion 13's branch figure is therefore not produced by this script;
# with a nightly toolchain set COVERAGE_BRANCH=1 (it adds the flag and --show-branch-summary), and say in the record which toolchain made it.
#
# OWED: the first run falls after the no-test window of 2026-12-09.
set -euo pipefail
HERE="$(cd "$(dirname "$0")" && pwd)"
ROOT="$(cd "$HERE/../../../.." && pwd)"
CRATE="$ROOT/plonk-verifier"
SYSROOT="$(rustc --print sysroot)"
BIN="$(ls -d "$SYSROOT"/lib/rustlib/*/bin 2>/dev/null | head -1)"
for t in llvm-profdata llvm-cov; do
  [ -x "$BIN/$t" ] || { echo "FAIL: $t is missing: rustup component add llvm-tools" >&2; exit 2; }
done
if [ -z "${AGC_HONEST_DIR:-}" ] || [ ! -f "$AGC_HONEST_DIR/honest-one.tsv" ] || [ ! -f "$AGC_HONEST_DIR/honest-two.tsv" ]; then
  echo "FAIL: AGC_HONEST_DIR must name Story 18.20's honest corpus (honest-one.tsv, honest-two.tsv). Make it with Story 18.20's real-prover leg (spec-18-20 T10;" >&2
  echo "      HONEST_COMMAND in plonk-verifier/tests/story_18_21_support/mod.rs). Without it the honest test fails by design and no coverage is merged." >&2
  exit 2
fi
WORK="${CI_LOCAL_TMP:-$HOME/scratch}/story-18-21-coverage"
rm -rf "$WORK"; mkdir -p "$WORK/prof"
FLAGS="-C instrument-coverage"
BRANCH_ARGS=()
if [ "${COVERAGE_BRANCH:-0}" = 1 ]; then FLAGS="$FLAGS -Z coverage-options=branch"; BRANCH_ARGS=(--show-branch-summary); fi
export CARGO_TARGET_DIR="$WORK/target" RUSTFLAGS="$FLAGS" LLVM_PROFILE_FILE="$WORK/prof/%p-%m.profraw"
export AGC_DIFF_SECONDS="${AGC_DIFF_SECONDS:-60}"
cd "$CRATE"
# the whole suite; the timing tests are skipped here only because instrumentation slows them (they run uninstrumented in the ordinary suite)
cargo test --release --locked --offline --tests -- --test-threads=1 --skip under_10_ms --skip within_the_budget 2>&1 | tee "$WORK/test.log"
shopt -s nullglob
PROFS=("$WORK"/prof/*.profraw)
[ "${#PROFS[@]}" -gt 0 ] || { echo "FAIL: no profile was written under $WORK/prof" >&2; exit 1; }
"$BIN/llvm-profdata" merge -sparse "${PROFS[@]}" -o "$WORK/merged.profdata"
OBJS=()
while IFS= read -r -d '' f; do OBJS+=(--object "$f"); done < <(find "$WORK/target/release/deps" -maxdepth 1 -type f -perm -u+x ! -name '*.so' ! -name '*.d' -print0)
[ "${#OBJS[@]}" -gt 0 ] || { echo "FAIL: no test binary under $WORK/target/release/deps" >&2; exit 1; }
FILTER=(--ignore-filename-regex '(/\.cargo/|/rustc/|/tests/|/target/)')
"$BIN/llvm-cov" report --instr-profile "$WORK/merged.profdata" "${OBJS[@]}" "${FILTER[@]}" "${BRANCH_ARGS[@]}" > "$HERE/summary.txt"
"$BIN/llvm-cov" show --instr-profile "$WORK/merged.profdata" "${OBJS[@]}" "${FILTER[@]}" --show-line-counts-or-regions --format=text \
  | awk '/^\/.*\.rs:$/{file=$0} /^ *[0-9]+\| *0\|/{print file" "$0}' > "$HERE/uncovered.txt"
{ echo "machine $(hostname)"; echo "commit $(git -C "$ROOT" rev-parse HEAD)$(git -C "$ROOT" diff --quiet || echo +dirty)"; echo "date $(date -u +%F)";
  echo "toolchain $(rustc --version)"; echo "branch coverage: $([ "${COVERAGE_BRANCH:-0}" = 1 ] && echo 'yes (nightly, -Z coverage-options=branch)' || echo 'NOT measured (stable: lines and regions only)')"; } >> "$HERE/summary.txt"
echo "wrote $HERE/summary.txt and $HERE/uncovered.txt ($(wc -l < "$HERE/uncovered.txt") uncovered lines: each gets a test or a reason in uncovered-reasons.md)"
