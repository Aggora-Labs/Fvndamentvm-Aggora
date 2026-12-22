#!/bin/bash
# Story 16.23 (N-4, category 19): the `assurance` job's first real step. A mutation job that passes by SKIPPING a suite whose input is missing is
# worse than no job, so every input of the four suites is checked here, BEFORE any of them starts, and a miss is a FAILURE that says what is
# missing and the one command that makes it:
#
#   bash toolchain/check_assurance_inputs.sh [<scratch-root>]      (scratch root: $1, else $RUNNER_TEMP, else $HOME/scratch)
#
# Inputs: the pinned Go (toolchain/pins.env GO_VERSION), the Ignition files (bn254_g1.dat, bn254_g2.dat in $AGC_CRS_DIR or ~/.bb-crs) against
# BN254_CRS_SHA256 and BN254_G2_SHA256, the verifier's corpus (payments.txt against its .sha256, corpus.txt, vk.bin) and corpus2 (corpus2.txt,
# vk1.bin, vk2.bin), cargo, rsync and protoc (the coupling script's node stage), and at least 15 GB free under the scratch root (the coupling
# script keeps a copy of the repository and two target directories there; the verifier's suite one target directory).
# Exit 0 only if nothing is missing; every miss is printed as "MISSING <thing>: <the one command that makes it>" and the exit status is 1.
set -u
ROOT="$(cd "$(dirname "$0")/.." && pwd)"
source "$ROOT/toolchain/pins.env"
SCRATCH="${1:-${RUNNER_TEMP:-$HOME/scratch}}"
CRS_DIR="${AGC_CRS_DIR:-$HOME/.bb-crs}"
MIN_FREE_GB="${AGC_ASSURANCE_MIN_FREE_GB:-15}"   # the override exists for toolchain/check_assurance_inputs_test.sh; the job uses 15
miss=0
missing() { printf 'MISSING %s: %s\n' "$1" "$2" >&2; miss=1; }
ok() { printf '  ok   %s\n' "$1"; }
sha() { sha256sum "$1" 2>/dev/null | cut -d' ' -f1; }

# every pin this script reads must be in toolchain/pins.env: under `set -u` a missing key would abort with "unbound variable" and no MISSING line
for k in GO_VERSION BN254_CRS_SHA256 BN254_G2_SHA256 GO_URL GO_TARBALL_SHA256; do
  [ -n "${!k:-}" ] || missing "the pin $k in toolchain/pins.env" "restore it: git -C $ROOT checkout -- toolchain/pins.env"
done
GO_VERSION="${GO_VERSION:-}"; BN254_CRS_SHA256="${BN254_CRS_SHA256:-}"; BN254_G2_SHA256="${BN254_G2_SHA256:-}"

# the pinned Go, at the path the job puts on PATH (check.sh and circuits/plonk/check.sh look there too)
GO_BIN="$HOME/toolchains/go/bin/go"
if [ ! -x "$GO_BIN" ]; then
  missing "the pinned Go $GO_VERSION at $GO_BIN" "source toolchain/pins.env; t=\$(mktemp -d); curl -sSfL -o \$t/go.tgz \$GO_URL && echo \"\$GO_TARBALL_SHA256  \$t/go.tgz\" | sha256sum -c && tar -xzf \$t/go.tgz -C \$t && mkdir -p ~/toolchains && mv \$t/go ~/toolchains/go"
else
  have="$("$GO_BIN" version 2>/dev/null | sed -n 's/^go version go\([0-9.]*\) .*/\1/p')"
  [ "$have" = "$GO_VERSION" ] && ok "Go $have" || missing "Go $GO_VERSION (found ${have:-no version output})" "reinstall the pinned Go over $HOME/toolchains/go (the 'Install the pinned Go' step of .github/workflows/ci.yml; GO_URL in toolchain/pins.env)"
fi

# the Ignition files: present AND the pinned bytes
fetch_hint="mkdir -p $CRS_DIR && curl -sSfL -r 0-268435455 -o $CRS_DIR/bn254_g1.dat https://crs.aztec.network/g1.dat && curl -sSfL -o $CRS_DIR/bn254_g2.dat https://crs.aztec.network/g2.dat"
for spec in "bn254_g1.dat:$BN254_CRS_SHA256:BN254_CRS_SHA256" "bn254_g2.dat:$BN254_G2_SHA256:BN254_G2_SHA256"; do
  f="$CRS_DIR/${spec%%:*}"; want="$(echo "$spec" | cut -d: -f2)"; pin="${spec##*:}"
  if [ ! -f "$f" ]; then missing "the Ignition setup file $f" "$fetch_hint"
  elif [ "$(sha "$f")" != "$want" ]; then missing "the pinned Ignition setup file $f (its sha256 is not $pin of toolchain/pins.env)" "rm $f; $fetch_hint"
  else ok "Ignition ${spec%%:*} matches $pin"; fi
done

# the verifier's corpora (committed; plonk-verifier/mutants.py reads them, the differential tests need them)
C="$ROOT/plonk-verifier/corpus"; C2="$ROOT/plonk-verifier/corpus2"
for f in "$C/corpus.txt" "$C/vk.bin" "$C/vk_toy.bin" "$C/payments.txt" "$C/payments.txt.sha256" "$C2/corpus2.txt" "$C2/vk1.bin" "$C2/vk2.bin"; do
  [ -s "$f" ] && ok "${f#$ROOT/}" || missing "${f#$ROOT/}" "git -C $ROOT checkout -- ${f#$ROOT/}   (it is committed: DW-808; if the file was never made, README of plonk-verifier/ says how)"
done
if [ -s "$C/payments.txt" ] && [ -s "$C/payments.txt.sha256" ]; then
  [ "$(sha "$C/payments.txt")" = "$(cut -d' ' -f1 "$C/payments.txt.sha256")" ] && ok "payments.txt matches its .sha256" || missing "payments.txt matching plonk-verifier/corpus/payments.txt.sha256" "git -C $ROOT checkout -- plonk-verifier/corpus/payments.txt"
fi

for t in cargo rsync protoc python3; do
  if command -v "$t" >/dev/null 2>&1; then ok "$t on PATH"; continue; fi
  case "$t" in
    cargo)  hint="curl https://sh.rustup.rs -sSf | sh   (rustup; then the pinned toolchain: rustup toolchain install ${RUST_VERSION:-1.95.0})" ;;
    protoc) hint="sudo apt-get install -y protobuf-compiler" ;;
    *)      hint="sudo apt-get install -y $t" ;;
  esac
  missing "$t on PATH" "$hint"
done

# Story 21.17 (Suite 4, wallet/scripts/wallet_mutants.py): the pinned cargo-mutants (the runner makes the prover assets itself from the Go and the Ignition files checked above)
cm_pin="${CARGO_MUTANTS_VERSION:-}"
if ! command -v cargo-mutants >/dev/null 2>&1; then missing "cargo-mutants on PATH (the wallet suite)" "cargo install cargo-mutants --version ${cm_pin:-<CARGO_MUTANTS_VERSION of toolchain/pins.env>} --locked"
elif [ -n "$cm_pin" ] && [ "$(cargo mutants --version 2>/dev/null | awk '{print $NF}')" != "$cm_pin" ]; then missing "cargo-mutants $cm_pin (the pin of toolchain/pins.env)" "cargo install cargo-mutants --version $cm_pin --locked --force"
else ok "cargo-mutants on PATH at the pin"; fi

# free space under the scratch root (its nearest existing parent, if the directory is not made yet)
d="$SCRATCH"; while [ ! -d "$d" ] && [ "$d" != "/" ]; do d="$(dirname "$d")"; done
# bytes, floored: `df -B1G` rounds UP, which would let 14.2 GB pass a 15 GB check
free_bytes="$(df --output=avail -B1 "$d" 2>/dev/null | tail -1 | tr -d ' ')"
case "$free_bytes" in ''|*[!0-9]*) free_bytes=0 ;; esac
need_bytes=$(( MIN_FREE_GB * 1024 * 1024 * 1024 ))
free_gb="$(awk -v b="$free_bytes" 'BEGIN { printf "%.1f", b / 1073741824 }')"
if [ "$free_bytes" -ge "$need_bytes" ]; then ok "scratch space: ${free_gb} GB free under $d (need $MIN_FREE_GB)"
else missing "$MIN_FREE_GB GB of scratch space under $SCRATCH (found ${free_gb} GB free on $d)" "free disk space, or give the run a bigger disk (for example a directory under \$HOME; /tmp is a small tmpfs on some machines)"; fi

if [ $miss -ne 0 ]; then echo "assurance: INPUTS MISSING: no suite was started (a missing input is a failure, never a skip)" >&2; exit 1; fi
echo "assurance: every input of the four suites is present"
