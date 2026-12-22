#!/usr/bin/env python3
"""Story 16.9 (T6b): collect every published (owed, age) pair recorded in testnet/results/**/*.json into `owed,age,source` rows.

It does no arithmetic: it only finds JSON objects that carry BOTH an integer-like `owed` and an integer `age` (the pair a spend publishes) and writes them
down, de-duplicated by (file, owed, age, nullifier or position) so a pair repeated inside one file is not counted twice. The Rust program decides what
each pair pins. Usage: python3 collect_tuples.py [results_dir] > tuples.csv
"""
import json
import pathlib
import sys

root = pathlib.Path(sys.argv[1] if len(sys.argv) > 1 else pathlib.Path(__file__).resolve().parents[2] / "testnet" / "results")
rows = []


def walk(node, src, seen):
    if isinstance(node, dict):
        if "owed" in node and "age" in node:
            try:
                owed, age = int(node["owed"]), int(node["age"])
            except (TypeError, ValueError):
                owed = age = None
            if owed is not None:
                key = (owed, age, json.dumps(node.get("nullifier", "")))
                if key not in seen:
                    seen.add(key)
                    rows.append((owed, age, src))
        for v in node.values():
            walk(v, src, seen)
    elif isinstance(node, list):
        for v in node:
            walk(v, src, seen)


for p in sorted(root.rglob("*.json")):
    try:
        data = json.loads(p.read_text())
    except (OSError, ValueError):
        continue
    walk(data, str(p.relative_to(root)), set())

print("owed,age,source")
for o, a, s in rows:
    print(f"{o},{a},{s}")
print(f"# {len(rows)} pairs from {root}", file=sys.stderr)
