#!/usr/bin/env python3
"""Join the parts of the honest corpus that several machines proved (AGC_HONEST_PART=k/n, plonk-verifier/tests/story_18_20_honest.rs).

    python3 toolchain/join_honest_parts.py <folder with one folder per part> <output folder>

Writes honest-one.tsv and honest-two.tsv in the order one machine would have written them. It fails, and writes nothing, unless the parts are
exactly 1 to n of one run (same seed, commit, prover and key), every statement is there once, and every proof was accepted by both verifiers.
"""
import json, sys
from pathlib import Path

LEAST = {"one": 2000, "two": 500}   # criterion 5 of Story 18.20
SAME = ("parts", "seed", "generated", "commit", "agc_prover_sha256", "vk_sha256", "zk")


def join(folder, circuit):
    parts = {}
    for record in sorted(folder.glob(f"*/honest-{circuit}.json")):
        r = json.loads(record.read_text())
        rows = (record.parent / f"honest-{circuit}.tsv").read_text().splitlines()
        if r["part"] in parts:
            raise ValueError(f"{circuit}: part {r['part']} is there twice")
        if not r["count"] == r["proved"] == r["accepted"] == len(rows):
            raise ValueError(f"{circuit}: part {r['part']}: {r['count']} statements, {r['proved']} proved, {r['accepted']} accepted, {len(rows)} lines")
        if (record.parent / f"refused-{circuit}.tsv").read_text():
            raise ValueError(f"{circuit}: part {r['part']} has refused proofs")
        parts[r["part"]] = (r, rows)
    if not parts:
        raise ValueError(f"{circuit}: no part found in {folder}")
    first = next(iter(parts.values()))[0]
    for r, _ in parts.values():
        for key in SAME:
            if r[key] != first[key]:
                raise ValueError(f"{circuit}: the parts differ in {key}: {r[key]} and {first[key]}")
    n, total = first["parts"], first["generated"]
    if sorted(parts) != list(range(1, n + 1)):
        raise ValueError(f"{circuit}: parts {sorted(parts)} of {n}")
    if total < LEAST[circuit]:
        raise ValueError(f"{circuit}: {total} statements, the criterion fixes at least {LEAST[circuit]}")
    # part k holds the statements k, k + n, k + 2n, ...
    for k, (_, rows) in parts.items():
        if len(rows) != len(range(k - 1, total, n)):
            raise ValueError(f"{circuit}: part {k} of {n} has {len(rows)} of its {len(range(k - 1, total, n))} proofs")
    whole = [parts[i % n + 1][1][i // n] for i in range(total)]
    if len({row.split("\t", 1)[0] for row in whole}) != total:
        raise ValueError(f"{circuit}: a statement is there twice")
    return whole


def main(folder, out):
    whole = {c: join(folder, c) for c in LEAST}
    out.mkdir(parents=True, exist_ok=True)
    for c, rows in whole.items():
        (out / f"honest-{c}.tsv").write_text("".join(row + "\n" for row in rows))
        print(f"{c}: {len(rows)} proofs")


if __name__ == "__main__":
    if len(sys.argv) != 3:
        sys.exit(__doc__)
    try:
        main(Path(sys.argv[1]), Path(sys.argv[2]))
    except (ValueError, KeyError, OSError) as e:
        sys.exit(f"the parts do not make the honest corpus: {e}")
