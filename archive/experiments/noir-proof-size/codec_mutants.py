#!/usr/bin/env python3
"""Story 1.19: the codec's mutation check. Breaks the codec six ways in a scratch copy of `proof-codec/` (the codec moved
out of `vbench/` in Story 13.6) and
reports whether `cargo test` catches each. Every line must say KILLED; a SURVIVED line is a test gap.

    ./codec_mutants.py        # about 8 minutes (it builds its own copy of the dependencies); needs no bb and does
                              # not touch the tree or proof-codec/target

Each mutant is one deliberate change to `proof-codec/src/lib.rs`:
  * the scalar bound (`< r`, not `< p`, not `<= r`),
  * the pairing object (D-33 item 2): `compress` skipping the all-zero check, the check reading only part of a
    word, and `decompress` putting back a non-zero object,
  * the proof layout with one word moved between two scalar groups (every count unchanged; only a real
    proof, the committed `tests/fixtures/*.proof`, can see it).
"""
import os
import shutil
import subprocess
import sys
import tempfile

HERE = os.path.dirname(os.path.abspath(__file__))
V = os.path.normpath(f"{HERE}/../../proof-codec")
# the sampled canonicity property is slow and is not what these mutants are for
TEST = "cargo test --release --locked -- --skip whatever_decodes"

MUTANTS = [
    ("scalar bound is p, not r", [("to_int(w) < Fr::MODULUS", "to_int(w) < Fq::MODULUS")]),
    ("scalar bound is <= r", [("to_int(w) < Fr::MODULUS", "to_int(w) <= Fr::MODULUS")]),
    ("compress skips check_pairing_zero", [("    check_pairing_zero(&proof[..PAIRING_WORDS * WORD])?;\n", "")]),
    ("the zero check reads only the low 16 bytes", [("w.iter().any(|b| *b != 0))", "w[16..].iter().any(|b| *b != 0))")]),
    ("decompress puts back a non-zero object", [
        ("out.extend_from_slice(&[0u8; WORD]), // not sent: always zero", "out.extend_from_slice(&[1u8; WORD]), // not sent: always zero"),
    ]),
    ("layout: a word moved between scalar groups", [
        ("SUMCHECK_EVALUATIONS + 1); // libra sum", "SUMCHECK_EVALUATIONS + 2); // libra sum"),
        ("scalars(&mut k, log_n + 4);", "scalars(&mut k, log_n + 3);"),
    ]),
]


def main():
    orig = open(f"{V}/src/lib.rs").read()
    survived = 0
    with tempfile.TemporaryDirectory() as tmp:
        for d in ("src", "tests"):
            shutil.copytree(f"{V}/{d}", f"{tmp}/{d}")
        for f in ("Cargo.toml", "Cargo.lock"):
            shutil.copy(f"{V}/{f}", f"{tmp}/{f}")
        # Its own target dir, never `proof-codec/target`: cargo names a workspace crate's artifacts from its package id
        # relative to the workspace root, so a mutant copy would overwrite the real crate's binaries there.
        env = dict(os.environ, CARGO_TARGET_DIR=f"{tmp}/target")
        # The unmutated copy must pass first, or every mutant below would count as KILLED for nothing.
        r = subprocess.run(TEST, shell=True, cwd=tmp, env=env, capture_output=True, text=True)
        if r.returncode != 0:
            sys.exit("the unmutated codec fails its own tests; fix that before reading any mutant\n" + r.stdout + r.stderr)
        print("baseline | unmutated codec passes", flush=True)
        for name, edits in MUTANTS:
            src = orig
            for a, b in edits:
                assert src.count(a) == 1, f"{name}: {a!r} matches {src.count(a)} places; the codec moved, update this script"
                src = src.replace(a, b)
            open(f"{tmp}/src/lib.rs", "w").write(src)
            # the sampled canonicity property is slow and is not what these mutants are for
            r = subprocess.run(TEST, shell=True, cwd=tmp, env=env, capture_output=True, text=True)
            out = r.stdout + r.stderr
            failed = sorted({l.split()[1] for l in out.splitlines() if l.startswith("test ") and l.endswith("FAILED")})
            killed = r.returncode != 0 and bool(failed)
            survived += not killed
            print(f"{'KILLED  ' if killed else 'SURVIVED'} | {name} | {', '.join(failed)}", flush=True)
    sys.exit(1 if survived else 0)


if __name__ == "__main__":
    main()
