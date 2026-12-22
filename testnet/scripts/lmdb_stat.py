#!/usr/bin/env python3
"""Per-table page counts of an LMDB environment, read from the file itself (no liblmdb, no python-lmdb, standard library only).

usage: python3 lmdb_stat.py PATH/data.mdb      prints one JSON object

What it reads (LMDB 0.9 on-disk format, 64-bit little-endian, the layout of mdb.c): the two meta pages (the one with the higher txnid is current), the
main DB's B-tree, and in it every named sub-database (a leaf node with F_SUBDATA whose data is an MDB_db). For each table: branch, leaf and overflow
pages, entries, depth, and bytes = pages * page size. "free_or_unaccounted_pages" is the file's pages (last_pg + 1) minus every table's pages minus the
main and free DBs' own pages: the pages LMDB keeps for reuse (its file never shrinks). Read while the node runs it sees the last committed meta; a
commit during the read can make it inconsistent, so the caller reads twice and compares. Test tooling (Story 4.8 L1), localnet only."""
import json, os, struct, sys

PAGEHDRSZ = 16
P_BRANCH, P_LEAF, P_OVERFLOW, P_META, P_LEAF2 = 0x01, 0x02, 0x04, 0x08, 0x20
F_BIGDATA, F_SUBDATA, F_DUPDATA = 0x01, 0x02, 0x04
MDB_MAGIC = 0xBEEFC0DE
DB_FMT = "<IHHQQQQQ"          # md_pad, md_flags, md_depth, branch, leaf, overflow, entries, root
DB_SZ = struct.calcsize(DB_FMT)  # 48


def parse_db(buf, off):
    pad, flags, depth, br, lf, ov, ent, root = struct.unpack_from(DB_FMT, buf, off)
    return {"pad": pad, "flags": flags, "depth": depth, "branch_pages": br, "leaf_pages": lf, "overflow_pages": ov, "entries": ent, "root": root}


def read_meta(f, off):
    f.seek(off)
    head = f.read(PAGEHDRSZ + 8 + 8 + 8 + 2 * DB_SZ + 16)
    magic, version = struct.unpack_from("<II", head, PAGEHDRSZ)
    if magic != MDB_MAGIC:
        return None
    o = PAGEHDRSZ + 8 + 8 + 8          # magic+version, mm_address, mm_mapsize
    free_db, main_db = parse_db(head, o), parse_db(head, o + DB_SZ)
    last_pg, txnid = struct.unpack_from("<QQ", head, o + 2 * DB_SZ)
    return {"version": version, "free": free_db, "main": main_db, "last_pg": last_pg, "txnid": txnid, "psize": free_db["pad"]}


def stat(path):
    with open(path, "rb") as f:
        m0 = read_meta(f, 0)
        if m0 is None:
            raise SystemExit(f"{path}: not an LMDB data file (bad magic on page 0)")
        psize = m0["psize"] or 4096
        m1 = read_meta(f, psize)
        meta = max([m for m in (m0, m1) if m], key=lambda m: m["txnid"])

        def page(pgno):
            f.seek(pgno * psize)
            return f.read(psize)

        tables = {}

        def walk(pgno):
            p = page(pgno)
            flags = struct.unpack_from("<H", p, 10)[0]
            lower = struct.unpack_from("<H", p, 12)[0]
            n = (lower - PAGEHDRSZ) >> 1
            for k in range(n):
                ptr = struct.unpack_from("<H", p, PAGEHDRSZ + 2 * k)[0]
                lo, hi, nflags, ksize = struct.unpack_from("<HHHH", p, ptr)
                if flags & P_BRANCH:
                    walk(lo | (hi << 16) | (nflags << 32))
                elif flags & P_LEAF:
                    key = p[ptr + 8: ptr + 8 + ksize]
                    if nflags & F_SUBDATA and not nflags & F_DUPDATA:
                        tables[key.decode(errors="replace")] = parse_db(p, ptr + 8 + ksize)
        if meta["main"]["root"] != 0xFFFFFFFFFFFFFFFF and meta["main"]["entries"]:
            walk(meta["main"]["root"])
    out = {"file": path, "file_bytes": os.path.getsize(path), "page_size": psize, "txnid": meta["txnid"], "file_pages": meta["last_pg"] + 1, "tables": {}}
    used = 0
    for name, d in sorted(tables.items()):
        pages = d["branch_pages"] + d["leaf_pages"] + d["overflow_pages"]
        used += pages
        out["tables"][name] = {"entries": d["entries"], "depth": d["depth"], "branch_pages": d["branch_pages"], "leaf_pages": d["leaf_pages"],
                               "overflow_pages": d["overflow_pages"], "bytes": pages * psize}
    own = sum(meta[k]["branch_pages"] + meta[k]["leaf_pages"] + meta[k]["overflow_pages"] for k in ("main", "free"))
    out["main_and_free_db_pages"] = own
    out["tables_bytes"] = used * psize
    out["free_or_unaccounted_pages"] = out["file_pages"] - used - own - 2      # 2 meta pages
    return out


if __name__ == "__main__":
    print(json.dumps(stat(sys.argv[1])))
