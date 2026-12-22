#!/bin/bash
# Story 1.6, review pass 2: the ciphertext binding measured on THE payment circuit, `circuits/payment/` (Story 2.4),
# with `CT_LEN` set to what this story measured, in a scratch copy. `circuits/payment/` itself is never touched.
#
#   bench/note_encryption/bind/payment.sh          (pinned nargo and bb on PATH; minutes, most of them the first build)
#
# What Story 1.6 hands Story 2.4 is `CT_LEN` and what it covers: `epk (32) || AEAD ciphertext (56)` = 88 bytes, bound
# together with the 32-byte tag field by Story 2.4's own in-circuit, domain-tagged Poseidon2 digest (`hash_ciphertext`
# in src/hash.nr, under TAG_CIPHERTEXT). `epk` must be inside the bound bytes: nothing else in a transaction binds it,
# so outside it any relay could replace it and the recipient could neither detect nor decrypt the note.
#
# The copy is circuits/payment's `Nargo.toml`, `src/` and `harness/` (without its target/), placed at the same depth
# under a scratch "repo" whose `reference/`, `archive/experiments/noir-proof-size/`, `Resources/` and `toolchain/` are symlinks to this
# repo's, so the harness's relative paths resolve unchanged. The ONLY edit is the one `CT_LEN` line in src/params.nr.
# Every digest is computed by Story 2.4's harness (barretenberg-rs's Poseidon2), never by a copy made here (NFR4).
#
# Runs Story 2.4's own tests/spends.rs (all of it; the three this story names must be among the passes) and its
# `measure` binary, then prints gates, the vk's log_circuit_size and the proof size under D-22 (Keccak transcript,
# ZK on). FAILS unless every spends.rs test passes with none ignored or filtered, the three named ones ran,
# log_circuit_size is 13, nargo and bb are the pinned binaries (toolchain/pins.env), measure's non-proof total is
# 216 + 2 x CT_LEN (D-32's itemisation), and circuits/payment and every directory the scratch copy links to (reference/,
# archive/experiments/noir-proof-size/, Resources/, toolchain/) have the same git state and content after the run as before it.
#
# The length is not typed here: it is read from this crate (`PAYMENT_CT_LEN`, printed by `--bin binding`), which
# tests/sizes.rs pins to `epk || ciphertext`.
#
# Environment: PAYMENT_TARGET=<dir> reuses a cargo target dir across runs (default: a fresh one in the scratch dir).
# It must not lie under circuits/payment: the CT_LEN = 88 build would mix into the real harness's cache.
set -euo pipefail
HERE="$(cd "$(dirname "$0")" && pwd)"
ROOT="$(cd "$HERE/../../.." && pwd)"
PAY="$(realpath "$ROOT/circuits/payment")"
NAMED=(
  a_ciphertext_or_tag_field_swapped_after_proving_is_rejected
  a_valid_spend_proves_and_verifies_under_the_genesis_configuration
  accepted_case_a_ciphertext_that_does_not_decrypt_to_the_note_still_verifies
)
die() { echo "payment.sh: $*" >&2; exit 1; }

for tool in nargo bb cargo git sha256sum; do command -v "$tool" > /dev/null || die "$tool is not on PATH"; done
# H-4: the result is labelled "pinned nargo and bb", so refuse any other (the version and the binary, as toolchain/check.sh does).
source "$ROOT/toolchain/pins.env"
[ "$(nargo --version | sed -n 's/^nargo version = //p')" = "$NARGO_VERSION" ] || die "nargo is not the pinned $NARGO_VERSION (toolchain/pins.env)"
[ "$(sha256sum "$(command -v nargo)" | cut -d' ' -f1)" = "$NARGO_BIN_SHA256" ] || die "the nargo on PATH is not the pinned binary (toolchain/pins.env)"
[ "$(bb --version)" = "$BB_VERSION" ] || die "bb is not the pinned $BB_VERSION (toolchain/pins.env)"
[ "$(sha256sum "$(command -v bb)" | cut -d' ' -f1)" = "$BB_BIN_SHA256" ] || die "the bb on PATH is not the pinned binary (toolchain/pins.env)"
for f in Nargo.toml src/params.nr harness/Cargo.toml harness/Cargo.lock harness/src harness/tests; do
  [ -e "$PAY/$f" ] || die "circuits/payment/$f not found: has Story 2.4's layout changed?"
done
if [ -n "${PAYMENT_TARGET:-}" ]; then
  PAYMENT_TARGET="$(realpath -m "$PAYMENT_TARGET")"   # absolute: cargo runs from the scratch harness below
  case "$PAYMENT_TARGET/" in "$PAY"/*) die "PAYMENT_TARGET must not lie under circuits/payment" ;; esac
fi

# epk 32 + AEAD ciphertext 56 (40 B plaintext + 16 B Poly1305), from the crate that defines the layout.
CT_LEN_MEASURED="$(cd "$HERE/.." && cargo run --release --locked --bin binding 2>/dev/null | sed -n 's/^payment_ct_len=//p')" \
  || die "cargo run --release --locked --bin binding failed (run it by hand to see why)"
[[ "$CT_LEN_MEASURED" =~ ^[0-9]+$ ]] || die "could not read payment_ct_len from cargo run --bin binding"

# The git state AND content of everything the run could write to: circuits/payment and the four linked directories.
WATCHED=(circuits/payment reference archive/experiments/noir-proof-size Resources toolchain)
state() {
  { git -C "$ROOT" status --porcelain --untracked-files=all -- "${WATCHED[@]}"
    git -C "$ROOT" diff HEAD -- "${WATCHED[@]}"
    git -C "$ROOT" ls-files --others --exclude-standard -z -- "${WATCHED[@]}" | (cd "$ROOT" && xargs -0 -r sha256sum); } | sha256sum
}

SCR="$(mktemp -d)" || exit 1
trap 'rm -rf "$SCR"' EXIT
BEFORE="$(state)"

# ---- the scratch copy ------------------------------------------------------------------------------------------------
R="$SCR/repo"
C="$R/circuits/payment"
mkdir -p "$C/harness" "$R/bench"
cp -r "$PAY/Nargo.toml" "$PAY/src" "$C/"
cp -r "$PAY/harness/Cargo.toml" "$PAY/harness/Cargo.lock" "$PAY/harness/src" "$PAY/harness/tests" "$C/harness/"
ln -s "$ROOT/reference" "$R/reference"
ln -s "$ROOT/archive/experiments/noir-proof-size" "$R/archive/experiments/noir-proof-size"
ln -s "$ROOT/Resources" "$R/Resources"
ln -s "$ROOT/toolchain" "$R/toolchain"

P="$C/src/params.nr"
OLD_LINE="$(grep -E '^pub global CT_LEN: u32 = [0-9]+;$' "$P" || true)"
[ "$(printf '%s\n' "$OLD_LINE" | grep -c .)" = 1 ] || die "src/params.nr has no single literal 'pub global CT_LEN: u32 = N;' line: has Story 2.4 changed it?"
sed -i "s/^pub global CT_LEN: u32 = [0-9]*;$/pub global CT_LEN: u32 = $CT_LEN_MEASURED;/" "$P"
grep -qx "pub global CT_LEN: u32 = $CT_LEN_MEASURED;" "$P" || die "the CT_LEN edit did not apply"
WANT=2; [ "$OLD_LINE" = "pub global CT_LEN: u32 = $CT_LEN_MEASURED;" ] && WANT=0   # already that: Story 2.4 adopted it
[ "$(diff "$PAY/src/params.nr" "$P" | grep -c '^[<>]' || true)" = "$WANT" ] || die "the copy differs from circuits/payment in more than the CT_LEN line"
PAY_HASH="$(cd "$PAY" && find Nargo.toml src harness/Cargo.toml harness/Cargo.lock harness/src harness/tests -type f -print0 | sort -z | xargs -0 sha256sum | sha256sum | cut -c1-16)"
echo "circuits/payment: HEAD $(git -C "$ROOT" rev-parse --short HEAD), content sha256 $PAY_HASH, uncommitted: '$(git -C "$ROOT" status --porcelain -- circuits/payment | tr '\n' ' ')'"
echo "scratch copy: '$OLD_LINE' -> 'pub global CT_LEN: u32 = $CT_LEN_MEASURED;'"
echo "nargo $(nargo --version | head -1 | sed 's/.*= //') · bb $(bb --version) · $(rustc --version)"

export CARGO_TARGET_DIR="${PAYMENT_TARGET:-$SCR/target}"
export AGC_HARNESS_WORK="$SCR/work"
cd "$C/harness"

# ---- 1. Story 2.4's whole-spend tests, at CT_LEN = 88 ----------------------------------------------------------------
echo
echo "== 1. cargo test --release --locked --test spends   (Story 2.4's harness, CT_LEN = $CT_LEN_MEASURED)"
set +e
TEST_OUT="$(cargo test --release --locked --test spends 2>&1)"; RC=$?
set -e
printf '%s\n' "$TEST_OUT" | grep -E '^test .* \.\.\. |^test result:' || true
[ "$RC" = 0 ] || { printf '%s\n' "$TEST_OUT" | tail -40 >&2; die "Story 2.4's spends.rs did not pass at CT_LEN = $CT_LEN_MEASURED (exit $RC)"; }
SUMMARY="$(printf '%s\n' "$TEST_OUT" | grep -E '^test result: ok\.' | tail -1)"
PASSED="$(printf '%s\n' "$SUMMARY" | sed -n 's/^test result: ok\. \([0-9]*\) passed; 0 failed; 0 ignored; 0 measured; 0 filtered out.*/\1/p')"
[ -n "$PASSED" ] || die "spends.rs did not report 'N passed; 0 failed; 0 ignored; 0 measured; 0 filtered out': '$SUMMARY'"
for t in "${NAMED[@]}"; do
  printf '%s\n' "$TEST_OUT" | grep -qx "test $t \.\.\. ok" || die "the named test $t did not run and pass"
done
echo "  the three tests Story 1.6 names passed: ${NAMED[*]}"

# ---- 2. Story 2.4's measure, at CT_LEN = 88 --------------------------------------------------------------------------
echo
echo "== 2. cargo run --release --locked --bin measure   (Story 2.4's report, CT_LEN = $CT_LEN_MEASURED)"
MEASURE_OUT="$(cargo run --release --locked --bin measure 2> "$SCR/measure.err")" || { tail -40 "$SCR/measure.err" >&2; die "measure failed"; }
printf '%s\n' "$MEASURE_OUT"

GATES="$(printf '%s\n' "$MEASURE_OUT" | sed -n 's/^gates (bb gates, before bb.s own overhead): *\([0-9]*\).*/\1/p')"
LOGN="$(printf '%s\n' "$MEASURE_OUT" | sed -n 's/^log_circuit_size (the vk.s first word): *\([0-9]*\).*/\1/p')"
PROOF="$(printf '%s\n' "$MEASURE_OUT" | sed -n 's/^proof: \([0-9]*\) B = .*/\1/p')"
CTL="$(printf '%s\n' "$MEASURE_OUT" | sed -n 's/^CT_LEN = \([0-9]*\) B.*/\1/p')"
REST="$(printf '%s\n' "$MEASURE_OUT" | sed -n 's/^ *non-proof total *\([0-9]*\) B.*/\1/p')"
for v in GATES LOGN PROOF CTL REST; do [ -n "${!v}" ] || die "could not read $v from measure's output (has its format changed?)"; done
[ "$CTL" = "$CT_LEN_MEASURED" ] || die "measure ran with CT_LEN = $CTL, not $CT_LEN_MEASURED"
[ "$LOGN" = 13 ] || die "log_circuit_size is $LOGN at CT_LEN = $CT_LEN_MEASURED, not 13"
# D-32 says Story 2.4's non-proof formula agrees exactly with this story's itemisation (216 + 2 x CT_LEN): check it, from measure's own figure.
[ "$REST" = "$((216 + 2 * CTL))" ] || die "measure's non-proof total is $REST B, not 216 + 2 x $CTL = $((216 + 2 * CTL)) B: Story 2.4's itemisation has changed"

AFTER="$(state)"
[ "$BEFORE" = "$AFTER" ] || die "circuits/payment or a linked directory (${WATCHED[*]}) changed during the run"

echo
echo "== RESULT (circuits/payment, CT_LEN = $CT_LEN_MEASURED, D-22: UltraHonk, ZK, Keccak transcript)"
echo "RESULT spends_passed=$PASSED ct_len=$CTL gates=$GATES log_circuit_size=$LOGN proof_B=$PROOF non_proof_B=$REST tx_B=$((PROOF + REST))"
echo "circuits/payment and ${WATCHED[*]:1}: git state and content unchanged by this run"
