#!/usr/bin/env bash
# Story 6.7a (D-921): THE REHEARSAL of the city key ceremony, end to end, on throwaway seeds. It runs the whole of `docs/authority-keys.md` §1c with the
# tool's own commands, on the machine that runs it, and proves four things a unit test cannot: the whole roster derives (28,414 hybrid keys) in a time
# the ceremony can plan around; the parts of three operators join into a table the node's parser accepts; every refusal the ceremony relies on is
# a real refusal of the real binary; and nothing of it lands in `Resources/` or `Public_keys/`.
#
#   testnet/scripts/city_ceremony_rehearsal.sh [--record FILE] [--threads N] [--keep]
#
# Story 26.4: section 0 also runs the two authority keys of the founder's sittings (made, backed up, tested; throwaway, TestNet). A pass is the last
# line `REHEARSAL PASSED` and exit 0.
# * Every seed is a REHEARSAL seed (`--rehearsal`): every file it makes ends `.rehearsal`, in a temporary directory under `$TMPDIR` (removed at the end unless
#   `--keep`). It never writes under the repository, and it makes no REAL seed or key. The interface check is satisfied by `--i-am-offline-anyway` (this
#   is a rehearsal, run on a machine that can be reached) on TestNet; MainNet's rehearsal runs through a pipe, which is allowed for a REHEARSAL seed alone.
# * The passphrase is a throwaway this script chose, passed over a pipe (`--passphrase-fd`), never as an argument.
# * Run it OUTSIDE any loop or agent session for the MainNet leg (the guard refuses there, and the script checks that refusal too, by planting a marker).
# * `--record FILE` writes the measured record (timings, hashes, every refusal's first line) as markdown to FILE; no secret and no seed-id of a real seed is in it.
# * `AGC_SIGN` names the binary; without it the script builds `cargo build --release --locked -p agc_node --bin agc_sign` (server builds: `-j 4`).
# Exit 0 only if every step held.
set -euo pipefail
HERE="$(cd "$(dirname "${BASH_SOURCE[0]}")" && pwd)"
ROOT="$(cd "$HERE/../.." && pwd)"
die() { echo "FAIL: $*" >&2; exit 1; }
RECORD=""; THREADS=""; KEEP=0
while [ $# -gt 0 ]; do
  case "$1" in
    --record) RECORD="${2:?--record FILE}"; shift 2 ;;
    --threads) THREADS="${2:?--threads N}"; shift 2 ;;
    --keep) KEEP=1; shift ;;
    -h|--help) awk 'NR > 1 { if (/^#/) { sub(/^# ?/, ""); print } else exit }' "$0"; exit 0 ;;
    *) die "unknown argument $1" ;;
  esac
done

if [ -z "${AGC_SIGN:-}" ]; then
  (cd "$ROOT/node" && cargo build --release --locked -j 4 -p agc_node --bin agc_sign) >&2
  AGC_SIGN="$ROOT/node/target/release/agc_sign"
fi
[ -x "$AGC_SIGN" ] || die "no agc_sign at $AGC_SIGN"

WORK="$(mktemp -d "${TMPDIR:-/tmp}/city-ceremony-rehearsal.XXXXXX")"
cleanup() { [ "$KEEP" = 1 ] || rm -rf "$WORK"; }
trap cleanup EXIT
PASS="a throwaway rehearsal passphrase"
LOG="$WORK/record.md"
say() { echo "$*" | tee -a "$LOG" >&2; }
THREAD_ARG=(); [ -z "$THREADS" ] || THREAD_ARG=(--threads "$THREADS")

# Runs agc_sign with the throwaway passphrase on descriptor 3 (a pipe); `$1` is how many lines it carries (1 to open, 2 to derive).
sign() {
  local lines="$1"; shift
  if [ "$lines" = 2 ]; then
    "$AGC_SIGN" "$@" --passphrase-fd 3 3< <(printf '%s\n%s\n' "$PASS" "a second throwaway passphrase")
  else
    "$AGC_SIGN" "$@" --passphrase-fd 3 3< <(printf '%s\n' "$PASS")
  fi
}
# A command that must be REFUSED: succeeds only if agc_sign exits non-zero and its message contains `$1`.
refused() {
  local needle="$1"; shift
  local out
  if out="$("$@" 2>&1 < /dev/null)"; then die "this was accepted and must not be: $*"; fi
  grep -qF -- "$needle" <<<"$out" || die "refused, but not for the reason '$needle': $out"
  say "- refused as it must be ($needle)"
}

say "# City key ceremony rehearsal (Story 6.7a), $(date -u +%Y-%m-%dT%H:%M:%SZ)"
say ""
say "binary: \`$("$AGC_SIGN" --version 2>/dev/null || echo agc_sign)\` sha256 $(sha256sum "$AGC_SIGN" | cut -d' ' -f1)"
say "machine: $(uname -sr), $(nproc) cores"
git -C "$ROOT" rev-parse HEAD >/dev/null 2>&1 && say "commit: $(git -C "$ROOT" rev-parse HEAD)"
say ""

# ---- 0. the two authority keys (Story 26.4: the founder's sittings 2 and 3, docs/operations/testnet-key-sittings.md) ------------------
say "## 0. TestNet: the Foundation key and the checkpoint key, made, backed up and tested"
ONES="$(printf '01%.0s' {1..32})"
for pair in "foundation foundation" "founder checkpoint"; do
  read -r role name <<<"$pair"
  mkdir -p "$WORK/$name/original" "$WORK/$name/backup"
  store="$WORK/$name/original/$role-testnet.store.rehearsal"
  pub="$WORK/$name/original/$name.hybrid.pub.rehearsal"
  made="$(sign 1 keygen --network testnet --role "$role" --out "$store" --pub "$pub" --comment "REHEARSAL, throwaway" --i-am-offline-anyway 2>/dev/null)"
  fingerprint="$(tail -n 1 <<<"$made")"
  [[ "$fingerprint" == SHA256:* ]] || die "$name: keygen printed no fingerprint"
  [ "$("$AGC_SIGN" fingerprint --pub "$pub")" = "$fingerprint $role REHEARSAL, throwaway" ] || die "$name: the public file and keygen disagree"
  cp "$store" "$pub" "$WORK/$name/backup/"
  key="$(awk '$1 == "agc-hybrid-v1" {print $2 $3}' "$pub")"
  for copy in original backup; do
    got="$(sign 1 city-key-public --network testnet --key-file "$WORK/$name/$copy/$role-testnet.store.rehearsal" 2>/dev/null)"
    [ "$got" = "$key" ] || die "$name: the $copy store does not hold the public file's key"
    if [ "$role" = foundation ]; then
      sign 1 foundation-pay --network localnet --no-policy-check --seq 0 --amount 1000000000 --to-pk "$ONES" --purpose "key ceremony test" --expiry-height 1 --yes \
        --key-file "$WORK/$name/$copy/$role-testnet.store.rehearsal" --out "$WORK/$name/$copy/test.hex.rehearsal" >/dev/null 2>&1
      kind=foundation-payment
    else
      sign 1 checkpoint --network localnet --no-policy-check --height 1 --hash "$ONES" --yes \
        --key-file "$WORK/$name/$copy/$role-testnet.store.rehearsal" --out "$WORK/$name/$copy/test.hex.rehearsal" >/dev/null 2>&1
      kind=checkpoint
    fi
    "$AGC_SIGN" verify --network localnet --kind "$kind" --key "$key" "@$WORK/$name/$copy/test.hex.rehearsal" >/dev/null || die "$name: the $copy store's test signature does not verify"
  done
  say "    $name: made, fingerprint agrees, original and backup hold the key and sign as it"
done

# ---- 1. three operators, three ranges, one roster ---------------------------------------------------------------------------------------
say "## 1. TestNet: three seed stores, three parts, one table"
RANGES=("0 10000" "10000 10000" "20000 8414")
PARTS=()
for i in 0 1 2; do
  read -r first count <<<"${RANGES[$i]}"
  sign 1 city-seed-make --network testnet --first "$first" --count "$count" --out "$WORK/op$i.seedstore.rehearsal" --rehearsal --i-am-offline-anyway 2>/dev/null \
    | sed 's/^/    /' | tee -a "$LOG" >&2
  start=$SECONDS
  sign 1 city-table --network testnet --seed-store "$WORK/op$i.seedstore.rehearsal" --out "$WORK/op$i.part.rehearsal" --i-am-offline-anyway "${THREAD_ARG[@]}" 2>/dev/null \
    | sed 's/^/    /' | tee -a "$LOG" >&2
  say "    derived cities $first..$((first + count)) in $((SECONDS - start)) s"
  PARTS+=(--part "$WORK/op$i.part.rehearsal")
done
"$AGC_SIGN" city-table-join --network testnet "${PARTS[@]}" --out "$WORK/table.bin.rehearsal" 2>/dev/null | sed 's/^/    /' | tee -a "$LOG" >&2
[ "$(stat -c %s "$WORK/table.bin.rehearsal")" = 1818496 ] || die "the joined table is not 1,818,496 bytes"
check="$("$AGC_SIGN" city-table-check "$WORK/table.bin.rehearsal")"
say "    city-table-check: $(tr '\n' ' ' <<<"$check")"
grep -q '^ok: 28414 rows' <<<"$check" || die "the table was not accepted"
[ -f "$WORK/table.bin.rehearsal.sha256.rehearsal" ] || die "the rehearsal table's hash line is not a .rehearsal file"
[ ! -e "$WORK/table.bin.rehearsal.sha256" ] || die "a rehearsal table wrote a plain .sha256"

# ---- 2. every part verifies, and a corrupted one names its row ----------------------------------------------------------------------------
say ""
say "## 2. Verify, and a corrupted row"
for i in 0 1 2; do
  sign 1 city-table-verify --network testnet --seed-store "$WORK/op$i.seedstore.rehearsal" --table "$WORK/op$i.part.rehearsal" --i-am-offline-anyway "${THREAD_ARG[@]}" 2>/dev/null \
    | sed 's/^/    /' | tee -a "$LOG" >&2
done
# A joined table verifies against each store's range, and a flipped byte in the table's row 12345 is named when operator 1 verifies it.
cp "$WORK/table.bin.rehearsal" "$WORK/broken.table.rehearsal"
# Flip the byte: writing a fixed value would change nothing one time in 256.
at=$((12345 * 64 + 40))
byte="$(od -An -tu1 -j "$at" -N 1 "$WORK/broken.table.rehearsal" | tr -d ' ')"
printf "\\$(printf '%03o' $((byte ^ 1)))" | dd of="$WORK/broken.table.rehearsal" bs=1 seek="$at" conv=notrunc 2>/dev/null
refused "row 12345 differs" sign 1 city-table-verify --network testnet --seed-store "$WORK/op1.seedstore.rehearsal" --table "$WORK/broken.table.rehearsal" --i-am-offline-anyway "${THREAD_ARG[@]}"

# ---- 3. a city's key, handed over, checked against the table ---------------------------------------------------------------------------
say ""
say "## 3. city-derive, one city per operator, against the joined table"
for pair in "0 5" "1 10007" "2 28413"; do
  read -r op city <<<"$pair"
  sign 2 city-derive --network testnet --seed-store "$WORK/op$op.seedstore.rehearsal" --city "$city" --out "$WORK/city$city.keystore.rehearsal" --pub "$WORK/city$city.pub.rehearsal" \
    --table "$WORK/table.bin.rehearsal" --i-am-offline-anyway 2>/dev/null | sed 's/^/    /' | tee -a "$LOG" >&2
  from_seed="$(sign 1 city-key-public --network testnet --seed-store "$WORK/op$op.seedstore.rehearsal" --city "$city" --i-am-offline-anyway 2>/dev/null)"
  from_key="$(printf '%s\n' "a second throwaway passphrase" | "$AGC_SIGN" city-key-public --network testnet --key-file "$WORK/city$city.keystore.rehearsal" --passphrase-fd 3 3<&0 2>/dev/null)"
  [ "$from_seed" = "$from_key" ] || die "city $city: the seed store and the city's key store give different public keys"
  say "    city $city: the seed store and the city's own key store agree on the public key"
done

# ---- 4. refusals of the real binary ---------------------------------------------------------------------------------------------------------
say ""
say "## 4. Refusals"
refused "outside the seed store's range" sign 1 city-key-public --network testnet --seed-store "$WORK/op0.seedstore.rehearsal" --city 10000 --i-am-offline-anyway
refused "exists" sign 1 city-seed-make --network testnet --first 0 --count 1 --out "$WORK/op0.seedstore.rehearsal" --rehearsal --i-am-offline-anyway
refused "ends \`.rehearsal\`" sign 1 city-seed-make --network testnet --first 0 --count 1 --out "$WORK/plain.seedstore" --rehearsal --i-am-offline-anyway
refused "never lands in Resources/" sign 1 city-table --network testnet --seed-store "$WORK/op0.seedstore.rehearsal" --out "$ROOT/Resources/x.rehearsal" --i-am-offline-anyway
refused "no part covers" "$AGC_SIGN" city-table-join --network testnet --part "$WORK/op0.part.rehearsal" --part "$WORK/op2.part.rehearsal" --out "$WORK/gap.rehearsal"
refused "overlaps" "$AGC_SIGN" city-table-join --network testnet --part "$WORK/op0.part.rehearsal" --part "$WORK/op0.part.rehearsal" --out "$WORK/overlap.rehearsal"
refused "does not open" "$AGC_SIGN" city-key-public --network testnet --seed-store "$WORK/op0.seedstore.rehearsal" --city 5 --i-am-offline-anyway --passphrase-fd 3 3< <(printf 'the wrong passphrase\n')

# ---- 5. MainNet, as a rehearsal -----------------------------------------------------------------------------------------------------------
say ""
say "## 5. MainNet (rehearsal seed only)"
refused "--mainnet-ceremony" sign 1 city-seed-make --network mainnet --first 0 --count 5 --out "$WORK/m.seedstore.rehearsal" --rehearsal
if ! env | grep -qE '^(CLAUDECODE|BMAD_LOOP_|CLAUDE_CODE_)'; then
  refused "made for testnet" sign 1 city-key-public --network mainnet --seed-store "$WORK/op0.seedstore.rehearsal" --city 5 --mainnet-ceremony --i-am-offline-anyway
  sign 1 city-seed-make --network mainnet --first 0 --count 5 --out "$WORK/m.seedstore.rehearsal" --rehearsal --mainnet-ceremony --i-am-offline-anyway 2>/dev/null \
    | sed 's/^/    /' | tee -a "$LOG" >&2
  sign 1 city-table --network mainnet --seed-store "$WORK/m.seedstore.rehearsal" --out "$WORK/m.part.rehearsal" --mainnet-ceremony --i-am-offline-anyway 2>/dev/null \
    | sed 's/^/    /' | tee -a "$LOG" >&2
  # The same store and a planted loop marker: refused whatever else is right.
  refused "loop or agent session" env BMAD_LOOP_RUN_DIR=/nowhere \
    "$AGC_SIGN" city-key-public --network mainnet --seed-store "$WORK/m.seedstore.rehearsal" --city 1 --mainnet-ceremony --i-am-offline-anyway --passphrase-fd 3 3< <(printf '%s\n' "$PASS")
else
  say "- the MainNet rehearsal leg was SKIPPED: this shell is inside a loop or agent session (the guard would refuse it, which is the point). Run it by hand."
fi

# ---- 6. nothing landed in the repository --------------------------------------------------------------------------------------------------
say ""
say "## 6. The repository is untouched"
# Any rehearsal or seed-store file, tracked or ignored, anywhere under Resources/ or Public_keys/ (find sees what `git status` hides: *.rehearsal and
# *.seedstore are gitignored).
stray="$(find "$ROOT/Resources" "$ROOT/Public_keys" \( -name '*.rehearsal' -o -name '*.seedstore' -o -name '*.rehearsal.*' -o -name '*.part' \) 2>/dev/null || true)"
[ -z "$stray" ] || die "the rehearsal left a file in Resources/ or Public_keys/: $stray"
if git -C "$ROOT" rev-parse >/dev/null 2>&1; then
  # The script runs on committed code: any change or untracked or ignored file under the two directories is a finding.
  dirty="$(git -C "$ROOT" status --porcelain --ignored -- Resources Public_keys | grep -vE '__pycache__' || true)"
  [ -z "$dirty" ] || die "Resources/ or Public_keys/ is not as committed: $dirty"
fi
( cd "$ROOT/Resources" && sha256sum -c city-signing-keys-testnet.bin.sha256 ) | sed 's/^/    /' | tee -a "$LOG" >&2
say "- Resources/ and Public_keys/ hold no rehearsal file, and the committed placeholder is unchanged"

say ""
say "REHEARSAL PASSED"
if [ -n "$RECORD" ]; then
  [ ! -e "$RECORD" ] || die "$RECORD exists: this script never writes over a file"
  cp "$LOG" "$RECORD"
fi
