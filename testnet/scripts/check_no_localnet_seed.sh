#!/usr/bin/env bash
# Story 8.7d (D-206, Jean's gate): a RELEASE agc_node must not carry the LocalNet Foundation signer's published seed.
# Story 12.30 (D-231 §2 (5)): nor the LocalNet founder CHECKPOINT key's published seed (`localnet-checkpoint-signer`), in agc_node or in the
# `agc_checkpoint` signing tool built beside it.
# Story 16.7 (DW-707): nor the two further seeds of the LocalNet 2-of-3 Foundation test set (`localnet-foundation-multisig`), and the new `agc_sign` tool is
# checked too: FOUR published seeds in all, in agc_node, agc_checkpoint and agc_sign.
# Story 23.4 (D-844): nor the label the Foundation signers' published SLH-DSA material is derived from.
# Story 23.5 (D-844): nor the label the founder checkpoint key's published SLH-DSA material is derived from.
# Story 4.8 (T7): and the marker string of the `localnet-width-preset` feature (a LocalNet-only prefill of the width windows), the sixth grep.
# Story 17.21 (D-828, EA-11): and the marker string of the `test-list7` feature (a LocalNet-only test seventh list from a height), the seventh grep.
# Story 16.25 (T8): and the marker string of the `localnet-small-sync-message` feature (a LocalNet-only lowering of the sync message limit; not a key), the fifth grep.
# Story 21.13 (D-835): and the marker string of the `localnet-lying-node` feature (a LocalNet-only test tool that makes the node lie to wallets).
# Story 19.13b (D-834): and the marker string of the `localnet-free-difficulty` feature (a LocalNet-only profile whose difficulty is free to move, with its own genesis).
# Story 6.7a (D-921 (b)): and the throwaway master of the city-key tool's known answers (CITY_THROWAWAY_MASTER_RAW in lib.sh), in its raw and its hex form, with a positive control
# of its own (it is test code, so no feature build carries it: the control is a file that does).
#
#   testnet/scripts/check_no_localnet_seed.sh [--self-test | --no-self-test] [path/to/agc_node ...]
#
# With no argument it builds the DEFAULT-features release agc_node, agc_checkpoint and agc_sign (`cargo build --release --locked -p agc_node`, no
# `--features`) and greps them for every published seed, label and test-feature marker listed above; with arguments it greps those binaries. Exit 0 if
# none carries any, 1 if one does. It also builds the feature binaries into a separate target directory and checks the grep SEES each of them where it
# belongs, so a passing run is not a grep that cannot find anything (`--self-test`, on by default when it builds; `--no-self-test` skips it). A binary
# named on the command line is never rebuilt, so no self-test runs for it (`--self-test` with a binary path is an error) and CI has its own
# positive-control steps beside this one.
source "$(dirname "${BASH_SOURCE[0]}")/lib.sh"
SELF_TEST=1; SELF_TEST_ASKED=0; BINS=()
for a in "$@"; do
  case "$a" in
    --self-test) SELF_TEST=1; SELF_TEST_ASKED=1 ;;
    --no-self-test) SELF_TEST=0 ;;
    -h|--help) awk 'NR > 1 { if (/^#/) { sub(/^# ?/, ""); print } else exit }' "$0"; exit 0 ;;
    *) BINS+=("$a") ;;
  esac
done
[ "$SELF_TEST_ASKED" = 0 ] || [ "${#BINS[@]}" -eq 0 ] || die "--self-test builds its own binaries: give it no binary path"
# name:string pairs, so a failure says which published seed, label or test-feature marker a binary carries.
SEEDS=(
  "the LocalNet Foundation signer's seed:$FOUNDATION_SEED"
  "the LocalNet Foundation 2-of-3 set's second seed:$FOUNDATION_SEED_2"
  "the LocalNet Foundation 2-of-3 set's third seed:$FOUNDATION_SEED_3"
  "the label of the LocalNet Foundation signers' SLH-DSA material (Story 23.4):$FOUNDATION_SLH_LABEL"
  "the LocalNet founder checkpoint key's seed:$CHECKPOINT_SEED"
  "the label of the LocalNet founder checkpoint key's SLH-DSA material (Story 23.5):$CHECKPOINT_SLH_LABEL"
  "the LocalNet small-sync-message feature's marker (Story 16.25):$SMALL_SYNC_MARKER"
  "the LocalNet width-preset feature's marker (Story 4.8 T7):$WIDTH_PRESET_MARKER"
  "the test-only seventh list feature's marker (Story 17.21):$TEST_LIST7_MARKER"
  "the lying node's marker (Story 21.13):$LYING_NODE_MARKER"
  "the LocalNet free-difficulty profile's marker (Story 19.13b):$FREE_DIFFICULTY_MARKER"
  "the city-key tool's throwaway master, raw bytes (Story 6.7a):$CITY_THROWAWAY_MASTER_RAW"
  "the city-key tool's throwaway master, hex (Story 6.7a):$CITY_THROWAWAY_MASTER_HEX"
)
if [ "${#BINS[@]}" -eq 0 ]; then
  say "building the default-features release agc_node, agc_checkpoint and agc_sign (no --features): they must NOT carry any published seed, label or test-feature marker"
  (cd "$REPO/node" && env $(cargo_env) cargo build --release --locked -p agc_node --bin agc_node --bin agc_checkpoint --bin agc_sign)
  BINS=("$AGC_NODE" "$(dirname "$AGC_NODE")/agc_checkpoint" "$(dirname "$AGC_NODE")/agc_sign")
else
  SELF_TEST=0
fi
# Story 6.7a: the positive control of the throwaway master's two forms. It is test code, so no build carries it; a file that does is what the grep must find
# (and a file that does not must pass), so a passing run is not a grep that cannot see the pattern. Always run: it builds nothing.
control_dir="$(mktemp -d)"
trap 'rm -rf "$control_dir"' EXIT
{ printf 'noise '; printf '%s' "$CITY_THROWAWAY_MASTER_RAW"; printf ' noise'; } > "$control_dir/raw"
{ printf 'noise '; printf '%s' "$CITY_THROWAWAY_MASTER_HEX"; printf ' noise'; } > "$control_dir/hex"
printf 'noise only' > "$control_dir/clean"
grep -qa "$CITY_THROWAWAY_MASTER_RAW" "$control_dir/raw" || die "positive control failed: the grep cannot find the throwaway master's raw form in a file that carries it"
grep -qa "$CITY_THROWAWAY_MASTER_HEX" "$control_dir/hex" || die "positive control failed: the grep cannot find the throwaway master's hex form in a file that carries it"
! grep -qa "$CITY_THROWAWAY_MASTER_RAW" "$control_dir/clean" || die "positive control failed: the grep finds the throwaway master's raw form in a file that does not carry it"
! grep -qa "$CITY_THROWAWAY_MASTER_HEX" "$control_dir/clean" || die "positive control failed: the grep finds the throwaway master's hex form in a file that does not carry it"
rm -rf "$control_dir"
say "positive control ok: the grep finds the throwaway master's raw and hex forms where they are, and nowhere else"
fail=0
for b in "${BINS[@]}"; do
  [ -f "$b" ] || die "$b does not exist"
  for entry in "${SEEDS[@]}"; do
    what="${entry%%:*}"; seed="${entry#*:}"
    if grep -qa "$seed" "$b"; then
      echo "FAIL: $b carries $what ($seed): a release binary must not carry it" >&2
      fail=1
    else
      say "ok: $b does not carry $what"
    fi
  done
done
if [ "$SELF_TEST" = 1 ] && [ "$fail" = 0 ]; then
  say "self-test: the same grep must FIND each seed, label and marker where it belongs in a --features localnet-foundation-multisig,localnet-checkpoint-signer,localnet-small-sync-message,localnet-width-preset,test-list7,localnet-lying-node,localnet-free-difficulty build (separate target dir)"
  tdir="$(mktemp -d)"; trap 'rm -rf "$tdir"' EXIT
  (cd "$REPO/node" && env $(cargo_env) CARGO_TARGET_DIR="$tdir" cargo build --release --locked --features localnet-foundation-multisig,localnet-checkpoint-signer,localnet-small-sync-message,localnet-width-preset,test-list7,localnet-lying-node,localnet-free-difficulty -p agc_node --bin agc_node --bin agc_checkpoint --bin agc_sign)
  for seed in "$FOUNDATION_SEED" "$FOUNDATION_SEED_2" "$FOUNDATION_SEED_3" "$FOUNDATION_SLH_LABEL" "$CHECKPOINT_SEED" "$CHECKPOINT_SLH_LABEL"; do
    grep -qa "$seed" "$tdir/release/agc_node" || die "self-test failed: the grep cannot find $seed in the feature agc_node build, so the check above proved nothing"
  done
  grep -qa "$SMALL_SYNC_MARKER" "$tdir/release/agc_node" || die "self-test failed: the grep cannot find the small-sync-message marker in the feature agc_node build, so the check above proved nothing"
  grep -qa "$WIDTH_PRESET_MARKER" "$tdir/release/agc_node" || die "self-test failed: the grep cannot find the width-preset marker in the feature agc_node build, so the check above proved nothing"
  grep -qa "$TEST_LIST7_MARKER" "$tdir/release/agc_node" || die "self-test failed: the grep cannot find the test-list7 marker in the feature agc_node build, so the check above proved nothing"
  grep -qa "$LYING_NODE_MARKER" "$tdir/release/agc_node" || die "self-test failed: the grep cannot find the lying-node marker in the feature agc_node build, so the check above proved nothing"
  grep -qa "$FREE_DIFFICULTY_MARKER" "$tdir/release/agc_node" || die "self-test failed: the grep cannot find the free-difficulty marker in the feature agc_node build, so the check above proved nothing"
  grep -qa "$CHECKPOINT_SEED" "$tdir/release/agc_checkpoint" || die "self-test failed: the grep cannot find the checkpoint seed in the feature agc_checkpoint build, so the check above proved nothing"
  grep -qa "$CHECKPOINT_SLH_LABEL" "$tdir/release/agc_checkpoint" || die "self-test failed: the grep cannot find the checkpoint SLH-DSA label in the feature agc_checkpoint build, so the check above proved nothing"
  # agc_sign reaches the Foundation's genesis set (to check a key against it) and the founder set (`checkpoint`), so it carries the three Foundation seeds AND
  # the checkpoint seed in the feature build: its checkpoint seed has a positive control too.
  for seed in "$FOUNDATION_SEED" "$FOUNDATION_SEED_2" "$FOUNDATION_SEED_3" "$FOUNDATION_SLH_LABEL" "$CHECKPOINT_SEED" "$CHECKPOINT_SLH_LABEL"; do
    grep -qa "$seed" "$tdir/release/agc_sign" || die "self-test failed: the grep cannot find $seed in the feature agc_sign build, so the check above proved nothing"
  done
  say "self-test ok: all four seeds, both SLH-DSA labels, and the small-sync-message, width-preset, test-list7, lying-node and free-difficulty markers are findable where they should be"
fi
exit "$fail"
