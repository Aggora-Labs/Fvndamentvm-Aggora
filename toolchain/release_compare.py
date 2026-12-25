#!/usr/bin/env python3
"""Story 28.1: compare two release builds byte for byte, and say which bytes differ.

    python3 -I toolchain/release_compare.py DIR_A DIR_B [--report FILE]

DIR_A and DIR_B are what toolchain/release_build.sh wrote. Every file of each, and every entry of each archive (its bytes and its header), is compared.
The exit status is 0 if all are identical, 1 if anything differs. For a program that differs the report names the ELF sections that differ."""
import struct, sys, tarfile, zlib
from pathlib import Path


def ranges(a, b, limit=8):
    """(count of differing bytes, the first `limit` differing ranges as (start, end), and the tail only one file has)."""
    count, found, start = abs(len(a) - len(b)), [], None
    step = 1 << 16
    for base in range(0, min(len(a), len(b)), step):
        x, y = a[base:base + step], b[base:base + step]
        if x == y:
            if start is not None:
                found.append((start, base)); start = None
            continue
        for i, (p, q) in enumerate(zip(x, y), base):
            if p != q:
                count += 1
                if start is None:
                    start = i
            elif start is not None:
                found.append((start, i)); start = None
    if start is not None:
        found.append((start, min(len(a), len(b))))
    found = found[:limit]
    if len(a) != len(b):
        found.append((min(len(a), len(b)), max(len(a), len(b))))
    return count, found


def sections(data):
    """{name: bytes} of a little-endian 64-bit ELF file, or {} for anything else."""
    if data[:6] != b"\x7fELF\x02\x01" or len(data) < 64:
        return {}
    try:
        shoff, = struct.unpack_from("<Q", data, 0x28)
        entsize, num, strndx = struct.unpack_from("<HHH", data, 0x3a)
        heads = [struct.unpack_from("<IIQQQQ", data, shoff + i * entsize) for i in range(num)]
        names = data[heads[strndx][4]:heads[strndx][4] + heads[strndx][5]]
        out = {}
        for name, kind, _, _, off, size in heads:
            key = names[name:names.index(b"\0", name)].decode("ascii", "replace")
            out[key] = b"" if kind == 8 else data[off:off + size]
        return out
    except (struct.error, IndexError, ValueError):
        return {}


def describe(name, a, b):
    count, found = ranges(a, b)
    lines = [f"- `{name}`: {count} bytes differ (sizes {len(a)} and {len(b)}); first ranges: " + (", ".join(f"0x{s:x}-0x{e:x}" for s, e in found) or "none")]
    sa, sb = sections(a), sections(b)
    for s in sorted(set(sa) | set(sb)):
        if sa.get(s) != sb.get(s):
            lines.append(f"  - section `{s}`: {len(sa.get(s, b''))} and {len(sb.get(s, b''))} bytes")
    return lines


def entries(path):
    with tarfile.open(path, "r:gz") as tar:
        return {m.name: ((m.mode, m.uid, m.gid, m.mtime, m.type), tar.extractfile(m).read() if m.isfile() else b"") for m in tar.getmembers()}


def compare(dir_a, dir_b):
    """The report's lines for every difference; empty when there is none."""
    a = {p.name: p for p in Path(dir_a).iterdir() if p.is_file()}
    b = {p.name: p for p in Path(dir_b).iterdir() if p.is_file()}
    out = [f"- `{n}` exists in one build only" for n in sorted(set(a) ^ set(b))]
    archives = [n for n in set(a) | set(b) if n.endswith(".tar.gz")]
    if not archives:
        out.append("- no archive in either build: nothing was compared")
    for n in sorted(set(a) & set(b)):
        x, y = a[n].read_bytes(), b[n].read_bytes()
        if x == y:
            continue
        out += describe(n, x, y)
        if n.endswith(".tar.gz"):
            try:
                ea, eb = entries(a[n]), entries(b[n])
            except (tarfile.TarError, zlib.error, OSError, EOFError) as e:
                out.append(f"- `{n}`: one of the two cannot be read as an archive, so its entries were not compared ({e})")
                continue
            out += [f"- entry `{e}` is in one archive only" for e in sorted(set(ea) ^ set(eb))]
            if list(ea) != list(eb):
                out.append("- the archives list their entries in different orders")
            for e in sorted(set(ea) & set(eb)):
                if ea[e][0] != eb[e][0]:
                    out.append(f"- entry `{e}`: header (mode, uid, gid, time, type) {ea[e][0]} and {eb[e][0]}")
                if ea[e][1] != eb[e][1]:
                    out += describe(e, ea[e][1], eb[e][1])
    return out


def main(argv):
    report = None
    if len(argv) == 4 and argv[2] == "--report":
        report, argv = argv[3], argv[:2]
    if len(argv) != 2:
        print(__doc__); return 2
    diff = compare(*argv)
    head = "# The two builds DIFFER" if diff else "# The two builds are byte for byte identical"
    sums = Path(argv[0], "SHA256SUMS")
    body = diff if diff else (["```", sums.read_text().rstrip(), "```"] if sums.is_file() else [])
    text = "\n".join([head, "", *body]) + "\n"
    print(text, end="")
    if report:
        Path(report).write_text(text)
    return 1 if diff else 0


if __name__ == "__main__":
    sys.exit(main(sys.argv[1:]))
