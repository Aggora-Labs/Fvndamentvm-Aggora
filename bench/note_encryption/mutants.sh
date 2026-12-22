#!/bin/bash
# Story 1.6: do the tests bite?  Break the code on purpose, in a scratch copy, and expect `cargo test` to fail.
#
#   bench/note_encryption/mutants.sh            (~90-100 seconds on the recorded laptop with a warm cargo registry: 92 s in
#                                               results/2026-09-27-review-pass-2.txt; it builds the dependencies once,
#                                               in a target dir of its own)
#
# Each mutant is applied to a COPY (never to this tree) and built in a target dir of its own: cargo reuses artifacts by
# workspace-relative path and mtime, so sharing this tree's target/ silently links the mutant into the real build (it
# happened once during this story). One mutant is EXPECTED to survive and is marked so: it is equivalent to the original.
# Exit status: 0 iff every mutant that should be caught is caught and the equivalent one survives.
set -uo pipefail
SRC="$(cd "$(dirname "$0")" && pwd)"
SCR="$(mktemp -d)" || exit 1
trap 'rm -rf "$SCR"' EXIT
export CARGO_TARGET_DIR="$(realpath -m "${MUT_TARGET:-$SCR/target}")"   # absolute: each mutant runs cargo from its own copy
ZNE="$(ls -d "${CARGO_HOME:-$HOME/.cargo}"/registry/src/*/zcash_note_encryption-0.5.0 2> /dev/null | head -1)"
bad=0

# judge <name> <expect: caught|survives> <cargo exit status> <cargo output>
# DID NOT BUILD when the COMPILER failed ("error[E..." or "could not compile"). A mutant is CAUGHT if any test FAILED, or
# if a test binary crashed (a signal, an abort), which cargo reports as "process didn't exit successfully": that refuses
# the mutant just as surely. ANY OTHER non-zero exit (a --locked refusal, an unresolvable patch, a registry error) means
# no test ran, and is DID NOT RUN, never CAUGHT. Otherwise it SURVIVED.
judge() {
  local name=$1 expect=$2 rc=$3 out=$4 failed why
  if printf '%s\n' "$out" | grep -qE '^error\[|^error: could not compile'; then
    echo "DID NOT BUILD: $name"; printf '%s\n' "$out" | grep -E '^error' -A5 | head -12; bad=1; return
  fi
  failed="$(printf '%s\n' "$out" | sed -n 's/^test \(.*\) \.\.\. FAILED$/\1/p' | paste -sd, -)"
  why="$failed"
  if [ -z "$why" ] && [ "$rc" != 0 ]; then
    local crash; crash="$(printf '%s\n' "$out" | grep -E "process didn't exit successfully" | head -1)"
    if [ -z "$crash" ]; then
      echo "DID NOT RUN: $name  (cargo exited $rc with no test result)"; printf '%s\n' "$out" | grep -E '^error' -A3 | head -8; bad=1; return
    fi
    why="a test binary crashed: $crash"
  fi
  if [ -n "$why" ]; then
    if [ "$expect" = caught ]; then echo "CAUGHT    $name  <- $why"; else echo "CAUGHT (expected to survive!)  $name  <- $why"; bad=1; fi
  else
    if [ "$expect" = survives ]; then echo "SURVIVES  $name  (equivalent to the original, as expected)"; else echo "SURVIVED  $name  <- NO TEST FAILED"; bad=1; fi
  fi
}

# mutant <name> <expect: caught|survives> <file> <python expression on `s`, the file's text>
mutant() {
  local name=$1 expect=$2 file=$3 expr=$4
  rm -rf "$SCR/m" && mkdir "$SCR/m" && cp -r "$SRC/Cargo.toml" "$SRC/Cargo.lock" "$SRC/build.rs" "$SRC/throughput.py" "$SRC/src" "$SRC/tests" "$SCR/m/"
  if ! python3 - "$SCR/m/$file" "$expr" << 'PY'
import sys
path, expr = sys.argv[1], sys.argv[2]
s = open(path).read()
before = s
s = eval(expr)
if s == before:
    sys.exit("the mutation did not change the file")
open(path, "w").write(s)
PY
  then echo "MUTATION NOT APPLIED: $name"; bad=1; return; fi
  local out rc
  out="$(cd "$SCR/m" && cargo test --release --locked 2>&1)"; rc=$?
  judge "$name" "$expect" "$rc" "$out"
}

L=src/lib.rs
mutant "M1  the view tag is a constant"                     caught   $L 's.replace("blake2b(b\"AGC_view_tag\", &[secret], 32)[0]", "0u8")'
mutant "M2  the commitment ignores the value"                caught   $L 's.replace("&self.value.to_le_bytes(), &note_r", "&[0u8; 8], &note_r")'
mutant "M3  Point::new accepts the identity and off-curve points" caught $L 's.replace("(!p.is_zero() && p.is_on_curve()).then_some(Point(p))", "Some(Point(p))")'
mutant "M4  the wallet accepts a view-tag mismatch"          caught   $L 's.replace("if view_tag(&secret) != out.tag_field[0] {", "if false {")'
mutant "M5  the KDF ignores the shared secret"               caught   $L 's.replace("&[&secret, &ephemeral_key.0], 32)", "&[&[0u8; 32], &ephemeral_key.0], 32)")'
mutant "M6  the plaintext is one byte longer"                caught   $L 's.replace("VALUE_LEN + RSEED_LEN;", "VALUE_LEN + RSEED_LEN + 1;")'
mutant "M7  ct_binding hashes only the first output"         caught   $L 's.replace("for o in outs {", "for o in outs.iter().take(1) {")'
mutant "M8  ct_binding keeps 32 hash bytes (top byte not 0)" caught   $L 's.replace("f[1..].copy_from_slice(&h.as_bytes()[..31]);", "f.copy_from_slice(h.as_bytes());")'
mutant "M9  shared_secret_x defaults an identity to x = 0"   caught   $L 's.replace("let x: Fq = p.x()?;", "let x: Fq = p.x().unwrap_or_default();")'
mutant "M10 the view-tag scan does not count a bad epk as malformed" caught $L 's.replace("""                stats.malformed += 1;
                continue;
            };
            let secret""", """                continue;
            };
            let secret""")'
mutant "M11 the scan does not count wrong-length records" caught $L 's.replace("""            stats.malformed += 1;
            continue;
        };
        if mode""", """            continue;
        };
        if mode""")'
mutant "M12 from_bytes accepts a longer record"              survives $L 's.replace("if b.len() != OUTPUT_LEN {", "if b.len() < OUTPUT_LEN {")'

# M13: the CRATE's ZIP 212 check (a note must reproduce its own epk from rseed) switched off, via a patched copy of the crate.
if [ -n "$ZNE" ]; then
  rm -rf "$SCR/m" "$SCR/zne" && mkdir "$SCR/m" && cp -r "$ZNE" "$SCR/zne" && cp -r "$SRC/Cargo.toml" "$SRC/Cargo.lock" "$SRC/build.rs" "$SRC/throughput.py" "$SRC/src" "$SRC/tests" "$SCR/m/"
  if python3 - "$SCR/zne/src/lib.rs" << 'PY'
import sys
p = sys.argv[1]; s = open(p).read()
old = "if let Some(derived_esk) = D::derive_esk(note) {"
assert s.count(old) == 1
open(p, "w").write(s.replace(old, "if let Some(derived_esk) = D::derive_esk(note).filter(|_| false) {"))
PY
  then
    printf '\n[patch.crates-io]\nzcash_note_encryption = { path = "../zne" }\n' >> "$SCR/m/Cargo.toml"
    out="$(cd "$SCR/m" && cargo test --release 2>&1)"; rc=$?   # no --locked: the patch changes the lockfile's source
    judge "M13 the crate's ZIP 212 esk-vs-epk check is disabled" caught "$rc" "$out"
  else
    echo "MUTATION NOT APPLIED: M13 (the crate's derive_esk line was not found exactly once)"; bad=1
  fi
else
  echo "SKIPPED   M13 (zcash_note_encryption 0.5.0 source not in ${CARGO_HOME:-~/.cargo}/registry/src)"; bad=1
fi

[ $bad = 0 ] && echo "all mutants behaved as expected" || echo "SOME MUTANT DID NOT BEHAVE AS EXPECTED"
exit $bad
