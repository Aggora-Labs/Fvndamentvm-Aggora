#!/usr/bin/env bash
# Story 1.17: the genesis roster's full verification pass, runnable by hand or from CI
# (.github/workflows/ci.yml calls this script — it is not only a script run by hand).
#
#   1. sha256sum -c against the committed hash — catches any change to the committed bytes.
#   2. build_roster.py --verify — checks the committed file on its own (header, row rules, totals, canonical bytes,
#      the sha256 pin); where the social layer's source is present it also re-projects from it (D-807), else SKIPPED.
#      Was: rebuilds from Resources/roster-2026-11/city-roster.csv (pinned by its .sha256)
#      and diffs the rebuild against the committed file byte for byte (D-806, D-16, D-19).
#   3. Determinism across locales (D-19): re-run --verify (re-render, and re-project where the social layer's source is
#      present) under LC_ALL=C and LC_ALL=tr_TR.UTF-8 (the
#      classic Turkish-dotless-i collation trap the old asciiname sort would have hit) and
#      assert an identical sha256 both times. In CI (CI=true) a missing tr_TR.UTF-8 locale
#      is a hard failure, not a skip — CI installs it explicitly, so a silent skip there
#      would mean the one check D-19 was about never actually ran.
#   4. compare_to_committed regression: corrupt a copy of the committed roster and assert
#      build_roster.py --verify actually catches it, so the drift-detection logic itself is
#      exercised, not only ever run against files that already agree.
#   5. Story 1.24 / 1.26 (D-843): edit ONE city's agc_per_year in a copy and RE-PIN the copy's sha256, so the hash cannot be what
#      catches it, and assert --verify refuses it by name ("do not follow D-843"): the exact recomputation of every amount from
#      the file's zones and the World Bank inputs file alone has teeth.
#   6. Story 1.26 (D-843): edit ONE figure of the inputs file in a copy and RE-PIN that copy's sha256, and assert --verify refuses
#      it by name ("do not follow D-843"): the amounts the committed roster carries no longer match the inputs. A copy with the
#      inputs file edited but NOT re-pinned is refused too, by its hash.
#   7. Story 23.3 (D-844): the three city key files (MainNet's placeholder, TestNet's copy of it since Story 6.7a, LocalNet's; 28,414 hybrid rows of 64 bytes each): their sha256 pins, each generator's --verify, and the throwaway-table refuse-list.
set -euo pipefail
cd "$(dirname "${BASH_SOURCE[0]}")"

echo "== 1/7  sha256sum -c city-zone-roster.csv.sha256 =="
sha256sum -c city-zone-roster.csv.sha256

echo
echo "== 2/7  python3 build_roster.py --verify (default locale) =="
python3 build_roster.py --verify

digest_of() {
  # Capture first: under pipefail a failing --verify piped straight into awk would exit the
  # script with its FAILED lines swallowed by awk, hiding why the locale leg failed.
  local out
  if ! out="$(LC_ALL="$1" python3 build_roster.py --verify)"; then
    echo "FAILED: build_roster.py --verify under LC_ALL=$1:" >&2
    echo "$out" >&2
    exit 1
  fi
  awk '/^sha256/ {print $NF}' <<<"$out"
}

echo
echo "== 3/7  determinism across locales =="
committed="$(awk '{print $1}' city-zone-roster.csv.sha256)"
d_c="$(digest_of C)"
echo "LC_ALL=C            -> $d_c"
if [ "$d_c" != "$committed" ]; then
  echo "FAILED: LC_ALL=C rebuild ($d_c) does not match the committed hash ($committed)" >&2
  exit 1
fi

tr_ran=0
if locale -a 2>/dev/null | grep -i '^tr_TR.utf8$' >/dev/null; then
  tr_ran=1
  d_tr="$(digest_of tr_TR.UTF-8)"
  echo "LC_ALL=tr_TR.UTF-8   -> $d_tr"
  if [ "$d_tr" != "$committed" ]; then
    echo "FAILED: LC_ALL=tr_TR.UTF-8 rebuild ($d_tr) differs — the Turkish dotless-i trap D-19 named" >&2
    exit 1
  fi
elif [ "${CI:-}" = "true" ]; then
  echo "FAILED: tr_TR.UTF-8 locale is not installed, and CI=true — .github/workflows/ci.yml" \
       "installs it explicitly, so a missing locale here must fail, not silently skip the" \
       "one check D-19 was specifically about" >&2
  exit 1
else
  echo "SKIPPED: tr_TR.UTF-8 locale is not installed on this machine (CI installs it explicitly)" >&2
fi


echo
echo "== 4/7  compare_to_committed catches a corrupted roster =="
tmpdir="$(mktemp -d)"
cleanup() { rm -rf "$tmpdir"; }
trap cleanup EXIT

cp city-zone-roster.csv "$tmpdir/city-zone-roster.csv"
cp city-zone-roster.csv.sha256 "$tmpdir/city-zone-roster.csv.sha256"

# Corrupt one byte of the committed copy's first data row (not the header) so it no longer
# matches its sha256 pin (D-807: the social layer's source is not needed to catch it).
python3 - "$tmpdir/city-zone-roster.csv" <<'PYEOF'
import sys
path = sys.argv[1]
data = bytearray(open(path, "rb").read())
header_end = data.index(b"\n") + 1
data[header_end] ^= 0x01
open(path, "wb").write(data)
PYEOF

set +e
tamper_out="$(python3 build_roster.py --out "$tmpdir/city-zone-roster.csv" --verify 2>&1)"
tamper_status=$?
set -e

if [ "$tamper_status" -eq 0 ]; then
  echo "FAILED: build_roster.py --verify accepted a corrupted roster — drift detection is broken" >&2
  echo "$tamper_out" >&2
  exit 1
fi
if ! printf '%s' "$tamper_out" | grep "but the file hashes to" >/dev/null; then
  echo "FAILED: corrupted roster was rejected, but not with the expected message" >&2
  echo "$tamper_out" >&2
  exit 1
fi
echo "OK: compare_to_committed correctly rejects a corrupted roster ($tamper_status, expected message present)"

echo
echo "== 5/7  a one-unit agc_per_year edit, re-pinned, is refused by the D-843 recomputation =="
cp city-zone-roster.csv "$tmpdir/city-zone-roster.csv"
python3 - "$tmpdir/city-zone-roster.csv" <<'PYEOF'
import sys
path = sys.argv[1]
lines = open(path, "rb").read().split(b"\n")
head, amount = lines[1].rsplit(b",", 1)       # row 0: the amount is the last field
lines[1] = head + b"," + str(int(amount) + 1).encode()
open(path, "wb").write(b"\n".join(lines))
PYEOF
(cd "$tmpdir" && sha256sum city-zone-roster.csv > city-zone-roster.csv.sha256)
set +e
d843_out="$(python3 build_roster.py --out "$tmpdir/city-zone-roster.csv" --source "$tmpdir/no-social-source.csv" --verify 2>&1)"
d843_status=$?
set -e
if [ "$d843_status" -eq 0 ]; then
  echo "FAILED: build_roster.py --verify accepted a re-pinned roster with one amount off by one AGC" >&2
  echo "$d843_out" >&2
  exit 1
fi
if ! printf '%s' "$d843_out" | grep "do not follow D-843" >/dev/null; then
  echo "FAILED: the edited roster was rejected, but not by the D-843 recomputation" >&2
  echo "$d843_out" >&2
  exit 1
fi
if printf '%s' "$d843_out" | grep "but the file hashes to" >/dev/null; then
  echo "FAILED: the copy's re-pin did not take: the hash, not D-843, caught the edit" >&2
  exit 1
fi
echo "OK: a one-unit amount edit with a matching sha256 is refused by name ($d843_status, \"do not follow D-843\")"

echo
echo "== 6/7  an edited inputs figure is refused: by its hash, and, re-pinned, by the D-843 recomputation =="
cp city-zone-roster.csv "$tmpdir/city-zone-roster.csv"
cp city-zone-roster.csv.sha256 "$tmpdir/city-zone-roster.csv.sha256"
cp allocation-inputs-worldbank.csv "$tmpdir/allocation-inputs-worldbank.csv"
cp allocation-inputs-worldbank.csv.sha256 "$tmpdir/allocation-inputs-worldbank.csv.sha256"
python3 - "$tmpdir/allocation-inputs-worldbank.csv" <<'PYEOF'
import sys
path = sys.argv[1]
lines = open(path, "rb").read().split(b"\n")
f = [i for i, l in enumerate(lines) if l.startswith(b"PK,")][0]   # Pakistan: score below the limit, so its multiplier follows its population
c = lines[f].split(b",")
c[1] = str(int(c[1]) * 2).encode()                                # its population doubled (a +1 would change no floored amount; the hash step covers a +1)
lines[f] = b",".join(c)
open(path, "wb").write(b"\n".join(lines))
PYEOF
# 6a: edited, NOT re-pinned: refused by the inputs file's hash
set +e
inp_out="$(python3 build_roster.py --out "$tmpdir/city-zone-roster.csv" --inputs "$tmpdir/allocation-inputs-worldbank.csv" --source "$tmpdir/no-social-source.csv" --verify 2>&1)"
inp_status=$?
set -e
if [ "$inp_status" -eq 0 ] || ! printf '%s' "$inp_out" | grep "its pin says" >/dev/null; then
  echo "FAILED: an edited, un-re-pinned inputs file was not refused by its hash" >&2
  echo "$inp_out" >&2
  exit 1
fi
# 6b: edited AND re-pinned: the hash is satisfied, the recomputation must refuse
(cd "$tmpdir" && sha256sum allocation-inputs-worldbank.csv > allocation-inputs-worldbank.csv.sha256)
set +e
inp_out="$(python3 build_roster.py --out "$tmpdir/city-zone-roster.csv" --inputs "$tmpdir/allocation-inputs-worldbank.csv" --source "$tmpdir/no-social-source.csv" --verify 2>&1)"
inp_status=$?
set -e
if [ "$inp_status" -eq 0 ]; then
  echo "FAILED: build_roster.py --verify accepted a re-pinned inputs file with one population figure doubled" >&2
  echo "$inp_out" >&2
  exit 1
fi
if ! printf '%s' "$inp_out" | grep "do not follow D-843" >/dev/null; then
  echo "FAILED: the edited inputs file was rejected, but not by the D-843 recomputation" >&2
  echo "$inp_out" >&2
  exit 1
fi
if ! printf '%s' "$inp_out" | grep "not the frozen ALLOCATION_INPUTS" >/dev/null; then
  echo "FAILED: a re-pinned inputs file was not refused by the frozen ALLOCATION_INPUTS sha256" >&2
  echo "$inp_out" >&2
  exit 1
fi
echo "OK: an inputs-figure edit is refused by its hash, and, re-pinned, by name ($inp_status, \"do not follow D-843\") and by the frozen sha256"

echo
echo "== 7/7  the three city key files: 28,414 hybrid rows of 64 bytes, their pins, and every rebuildable half (Story 23.3, D-844) =="
sha256sum -c city-signing-keys.bin.sha256
sha256sum -c city-signing-keys-localnet.bin.sha256
# Story 6.7a (D-921 (c)): TestNet's own table file (a byte copy of MainNet's until Story 6.7): its pin, its length, and, if a built `agc_sign` is at hand
# (AGC_SIGN, or node/target/release/agc_sign), the node's own parser accepting it.
sha256sum -c city-signing-keys-testnet.bin.sha256
[ "$(wc -c < city-signing-keys-testnet.bin)" = 1818496 ] || { echo "FAILED: city-signing-keys-testnet.bin is not 1,818,496 bytes (28,414 rows of 64)" >&2; exit 1; }
agc_sign_bin="${AGC_SIGN:-../node/target/release/agc_sign}"
if [ -x "$agc_sign_bin" ]; then
  "$agc_sign_bin" city-table-check city-signing-keys-testnet.bin
else
  echo "   (no built agc_sign at $agc_sign_bin: the node's parser is not run on the TestNet table here; set AGC_SIGN to run it)"
fi
# Story 6.7a (D-921 (b), layer 4): no committed table is one made from a throwaway seed.
# The list must be readable: `grep` exits 2 on a missing file, which `if` would read as "not listed", so a missing list is a failure of its own.
[ -r throwaway-city-tables.sha256 ] || { echo "FAILED: throwaway-city-tables.sha256 is missing or unreadable: the throwaway-table refuse-list cannot be checked" >&2; exit 1; }
for f in city-signing-keys.bin city-signing-keys-testnet.bin; do
  h="$(sha256sum "$f" | cut -d' ' -f1)"
  # MainNet's and TestNet's tables are the genesis inputs: a listed hash in either is refused. LocalNet's own table is published on purpose and is never listed or checked here.
  if grep -Eiq "^$h( |\$)" throwaway-city-tables.sha256; then
    echo "FAILED: $f is a table made from a throwaway seed (listed in throwaway-city-tables.sha256): never a genesis input" >&2
    exit 1
  fi
done
python3 build_placeholder_city_keys.py --verify
python3 build_localnet_city_keys.py --verify
echo "OK: the key files (MainNet's, TestNet's copy and LocalNet's) match their pins and every Ed25519 half (and the placeholder's SLH-DSA halves) rebuilds;" \
     "'python3 build_localnet_city_keys.py --verify --full' (about 5 minutes) also rebuilds the LocalNet SLH-DSA halves"

echo
# Printed only after all seven steps pass, so a later failure never follows an "OK".
if [ "$tr_ran" = "1" ]; then
  echo "OK: committed file, --verify and both locale rebuilds (C and tr_TR.UTF-8) all agree on $committed"
else
  echo "OK: committed file, --verify and the LC_ALL=C rebuild all agree on $committed;" \
       "tr_TR.UTF-8 leg was SKIPPED (locale not installed on this machine)"
fi
