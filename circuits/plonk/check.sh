#!/bin/bash
# The whole check of circuits/plonk (Story 14.4), offline. Needs: the pinned Go (toolchains/go), cargo, the Ignition files in $AGC_CRS_DIR or ~/.bb-crs.
#   circuits/plonk/check.sh            tests only (since Story 24.7a also the real keys' proofs, the thief test against the installed agc_prover and a two-process setup; since
#                                      Story 18.20 the census of assertions and the cheating prover, which needs ~/.agc-plonk and writes to a temporary AGC_CHEAT_DIR; not timed)
#   circuits/plonk/check.sh --all      also the two mutation suites (one-input, two-input; Story 24.7a removed the replaced circuits' two); about 28 minutes on the main machine, 2026-12-08, with Story 24.7c's mutants and proofs (19 before)
set -euo pipefail
case "${1:-}" in ""|--all) ;; *) echo "usage: circuits/plonk/check.sh [--all]" >&2; exit 2;; esac
[ $# -le 1 ] || { echo "usage: circuits/plonk/check.sh [--all]" >&2; exit 2; }
cd "$(dirname "$0")"
export PATH="$HOME/toolchains/go/bin:$HOME/.cargo/bin:$PATH" GOFLAGS=-mod=vendor GOPROXY=off GOTOOLCHAIN=local
echo "== payment/constants_gen.go equals poseidon2/src/constants.rs"
python3 gen_constants.py --check || { echo "FAILED STEP: gen_constants.py --check: payment/constants_gen.go differs from poseidon2/src/constants.rs; run python3 circuits/plonk/gen_constants.py" >&2; exit 1; }
echo "== Rust vectors (and that testdata/cases.json and cases2.json are what they write)"; (cd vectors && cargo test --release --locked -q)
# Story 18.20: the generator binary (a census mutant's run needs vectors/target/release/agc-plonk-vectors; cargo test does not write it)
(cd vectors && cargo build --release --locked -q)
echo "== the mutation runner's own tests, the circuits' wire tables are complete (Story 24.7c), and every why-tagged assertion has its row, mutant and case (Story 18.20)"
python3 -m unittest discover -s . -p 'test_mutants_runner.py' -q
python3 ../../toolchain/test_assurance_counts.py   # DW-1887: ci.yml's summary-line count is the number of suites below
python3 mutants_v2.py --check-table
python3 mutants2_v2.py --check-table
python3 mutants_v2.py --check-census    # writes testnet/results/story-18-20/assertions-one.tsv
python3 mutants2_v2.py --check-census   # writes testnet/results/story-18-20/assertions-two.tsv
echo "== go vet"; go vet ./...
echo "== the cheating prover (Story 18.20 criterion 4): false witnesses through a patched SCRATCH copy of gnark; the vendored tree is checked unchanged"
# always run it (a preset AGC_CHEAT_DIR is reused as the output directory, never trusted as already made); a temporary one only when unset
if [ -z "${AGC_CHEAT_DIR:-}" ]; then
  AGC_CHEAT_DIR="$(mktemp -d "${TMPDIR:-/tmp}/agc-cheat.XXXXXX")"
  trap 'rm -rf "$AGC_CHEAT_DIR"' EXIT   # only the directory this script made; a preset one is the caller's
fi
export AGC_CHEAT_DIR; results/cheating-prover.sh
echo "== go test (-mod=vendor, no network)"; go test ./... -count=1
echo "== real proofs of both circuits under the REAL keys, with the Rust verifier (Story 24.7a; the Go side, cmd/agc-prove-v2 and agc_prover, ran in go test above)"
(cd ../../plonk-verifier && cargo test --release --locked -q --test story_24_7a_real_keys)
echo "== the cheating prover's proofs refused by the Rust verifier under the pinned keys, by name (Story 18.20 criterion 4; AGC_CHEAT_DIR from above)"
(cd ../../plonk-verifier && cargo test --release --locked -q --test story_18_20_cheating -- --include-ignored)   # #[ignore = DW-2239]: it needs AGC_CHEAT_DIR
if [ "${1:-}" = "--all" ]; then
  echo "== mutation suite (one-input circuit, payment/; Story 17.26a, the running suite since Story 24.7a)"; python3 mutants_v2.py
  echo "== mutation suite (two-input circuit, payment2/; Story 17.26a, the running suite since Story 24.7a)"; python3 mutants2_v2.py
fi
echo "circuits/plonk: all checks passed"
