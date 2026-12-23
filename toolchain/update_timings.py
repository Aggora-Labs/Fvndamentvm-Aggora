#!/usr/bin/env python3
"""Bring a file of test times up to date from the logs of a full run: `test_shards.py` prints one `TIMINGS {...}` line per machine.
Usage: update_timings.py testnet/results/test-speed/tari_core-timings.json <log> [<log> ...]
The file decides what a quick run leaves out (`--skip-over`) and how the tests are spread over the machines. It decides nothing about a full run's content."""
import json, sys


def merged(old: dict, logs: list[str]) -> dict:
    new = {}
    for text in logs:
        for line in text.splitlines():
            if "TIMINGS {" in line: new.update(json.loads(line[line.index("TIMINGS {") + 8:]))
    return {**old, **new}


if __name__ == "__main__":
    if len(sys.argv) < 3: sys.exit(__doc__)
    path, logs = sys.argv[1], [open(f, errors="replace").read() for f in sys.argv[2:]]
    old = json.load(open(path)); new = merged(old, logs)
    if new == old: sys.exit("no TIMINGS line in these logs, or nothing changed")
    with open(path, "w") as f: json.dump(new, f, indent=0, sort_keys=True); f.write("\n")
    print(f"{path}: {sum(new[k] != old.get(k) for k in new)} times changed, {len(new) - len(old)} tests added")
