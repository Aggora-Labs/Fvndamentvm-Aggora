#!/usr/bin/env python3
"""Story 6.7a (D-921 (b), layer 4) and 26.4 (DW-2337): refuse a city key table made from a throwaway seed.

    python3 -I toolchain/refuse_throwaway_tables.py <list> <table>...

The list holds one `<64 hex>  <label>` line each (and `#` comments). A table is refused if the SHA-256 of the WHOLE file is listed, or the SHA-256
of ANY of its 64-byte rows is (so a table that holds one published practice key is refused, whole-table hash or not). A table is refused too if it shares
any 32-byte half with LocalNet's table, `city-signing-keys-localnet.bin` beside the list: the secrets of those keys are published, and no list has to be
kept for them. Exit 0: no table is refused.
Exit 1: a table is refused (it is named). Exit 2: the list or a table cannot be read, the list holds no hash or a malformed line, or a table is not
made of whole rows. It reads nothing else and writes nothing."""
import hashlib
import os
import re
import sys

ROW = 64
HALF = 32
LOCALNET = "city-signing-keys-localnet.bin"


def main(argv):
    if len(argv) < 3:
        print(f"usage: {argv[0]} <list> <table>...", file=sys.stderr)
        return 2
    listed = {}
    try:
        with open(argv[1], encoding="utf-8") as f:
            for number, line in enumerate(f.read().split("\n"), 1):
                if not line.strip() or line.startswith("#"):
                    continue
                m = re.fullmatch(r"([0-9a-fA-F]{64})  (\S.*)", line)
                if not m:
                    print(f"FAILED: {argv[1]}:{number}: not `<64 hex>  <label>`", file=sys.stderr)
                    return 2
                listed[m.group(1).lower()] = m.group(2)
        if not listed:
            print(f"FAILED: {argv[1]} lists no hash: an empty refuse-list refuses nothing", file=sys.stderr)
            return 2
        published_table = os.path.join(os.path.dirname(argv[1]), LOCALNET)
        with open(published_table, "rb") as f:
            localnet = f.read()
        if not localnet or len(localnet) % ROW:
            print(f"FAILED: {published_table} is not made of {ROW}-byte rows", file=sys.stderr)
            return 2
        published = {localnet[i:i + HALF] for i in range(0, len(localnet), HALF)}
        for path in argv[2:]:
            with open(path, "rb") as f:
                table = f.read()
            if not table or len(table) % ROW:
                print(f"FAILED: {path} is not made of {ROW}-byte rows", file=sys.stderr)
                return 2
            whole = listed.get(hashlib.sha256(table).hexdigest())
            if whole is not None:
                print(f"FAILED: {path} is a table made from a throwaway seed (listed in throwaway-city-tables.sha256: {whole}): never a genesis input", file=sys.stderr)
                return 1
            for row in range(len(table) // ROW):
                label = listed.get(hashlib.sha256(table[row * ROW:(row + 1) * ROW]).hexdigest())
                if label is not None:
                    print(f"FAILED: {path} row {row} is a key made from a throwaway seed (listed in throwaway-city-tables.sha256: {label}): never a genesis input", file=sys.stderr)
                    return 1
            for at in range(0, len(table), HALF):
                if table[at:at + HALF] in published:
                    print(f"FAILED: {path} row {at // ROW} holds one of LocalNet's published keys: never a genesis input", file=sys.stderr)
                    return 1
    except (OSError, UnicodeDecodeError) as e:
        print(f"FAILED: the throwaway-table refuse-list cannot be checked: {e}", file=sys.stderr)
        return 2
    return 0


if __name__ == "__main__":
    sys.exit(main(sys.argv))
