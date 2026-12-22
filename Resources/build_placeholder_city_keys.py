#!/usr/bin/env python3
"""Story 5.1a, widened by Story 23.3 (D-844): the PLACEHOLDER genesis city-key fixture, `city-signing-keys.bin`.

    python3 build_placeholder_city_keys.py            # write city-signing-keys.bin + .sha256
    python3 build_placeholder_city_keys.py --verify   # rebuild and diff against the committed file

28,414 HYBRID public keys, 64 bytes each (1,818,496 bytes), row `i` = the city at position `i` of
`city-zone-roster.csv` (ascending city_uid, D-806): `ed25519_pk || slh_pk` (`docs/mechanisms.md` §1.5). The file is raw: no
header, no private half. It was 28,414 Ed25519 keys of 32 bytes (909,248 bytes) before Story 23.3; the Ed25519 half of every row is
that earlier key, unchanged.

WHAT THIS IS NOT. It is not the launch key set. Generating, custodying and publishing 28,414
keypairs is an operations task (D-45 item 4: hardware token, never on the web server); the launch
set replaces this file, and the sha256 in the node changes with it. This one exists so the node,
its tests and the testnet have a distinct, reproducible key per city to check against.

WHY NO PRIVATE KEY EXISTS. The Ed25519 half is a hash-to-point of public data (domain tag, city_uid,
counter), multiplied by the cofactor 8 so it lies in the prime-order subgroup. Nobody chose a
secret scalar, so nobody knows one. The SLH-DSA half of row `i` is SHA-256(b"AGC/v1/placeholder-city-slh" || i as u32
little-endian): a hash of a public label, so a secret key for it would be a preimage search and nobody holds one (an
SLH-DSA public key is any 32 bytes, FIPS 205 has no invalid one). No signature under any of these keys can be produced. That is
the point -- no private key is in the repository because none exists. Any key that signs is
generated in a test, at run time, and thrown away.
"""
import csv, hashlib, sys, os

HERE = os.path.dirname(os.path.abspath(__file__))
P = 2**255 - 19
D = (-121665 * pow(121666, P - 2, P)) % P
I = pow(2, (P - 1) // 4, P)  # sqrt(-1)
L = 2**252 + 27742317777372353535851937790883648493
TAG = b"AGC/v1/city-key-placeholder"
SLH_TAG = b"AGC/v1/placeholder-city-slh"


def decompress(y):
    """Edwards25519 point (x, y) with even x, or None when y is not on the curve."""
    u = (y * y - 1) % P
    v = (D * y * y + 1) % P
    x2 = u * pow(v, P - 2, P) % P
    x = pow(x2, (P + 3) // 8, P)
    if (x * x - x2) % P != 0:
        x = x * I % P
    if (x * x - x2) % P != 0:
        return None
    if x & 1:
        x = P - x
    return (x, y)


def add(a, b):
    (x1, y1), (x2, y2) = a, b
    t = D * x1 * x2 * y1 * y2 % P
    x3 = (x1 * y2 + x2 * y1) * pow(1 + t, P - 2, P) % P
    y3 = (y1 * y2 + x1 * x2) * pow(1 - t, P - 2, P) % P
    return (x3, y3)


def encode(pt):
    x, y = pt
    return (y | ((x & 1) << 255)).to_bytes(32, "little")


def derive(city_uid):
    counter = 0
    while True:
        h = hashlib.sha512(TAG + city_uid.to_bytes(8, "big") + counter.to_bytes(4, "big")).digest()[:32]
        y = int.from_bytes(h, "little") & ((1 << 255) - 1)
        counter += 1
        if y >= P:
            continue
        pt = decompress(y)
        if pt is None:
            continue
        for _ in range(3):  # x8: into the prime-order subgroup
            pt = add(pt, pt)
        if pt == (0, 1):
            continue
        return encode(pt)


def build():
    with open(os.path.join(HERE, "city-zone-roster.csv"), newline="", encoding="utf-8") as f:
        ids = [int(r["city_uid"]) for r in csv.DictReader(f)]
    # Explicit checks, not `assert`: `python -O` strips asserts, and these two are the fixture's whole contract.
    if len(ids) != 28414 or ids != sorted(set(ids)):
        sys.exit("FAILED: roster must be 28,414 strictly ascending city_uids (D-808)")
    ed_halves = [derive(g) for g in ids]
    slh_halves = [hashlib.sha256(SLH_TAG + i.to_bytes(4, "little")).digest() for i in range(len(ids))]
    # D-844: "a key once used is never re-used" holds for each half separately, and the two halves of a key differ.
    if len(set(ed_halves)) != len(ed_halves) or len(set(slh_halves)) != len(slh_halves):
        sys.exit("FAILED: each half must be distinct across the table")
    if any(e == s for e, s in zip(ed_halves, slh_halves)):
        sys.exit("FAILED: the two halves of a key must differ")
    return b"".join(e + s for e, s in zip(ed_halves, slh_halves))


if __name__ == "__main__":
    blob = build()
    digest = hashlib.sha256(blob).hexdigest()
    path = os.path.join(HERE, "city-signing-keys.bin")
    if "--verify" in sys.argv:
        # Both committed files: the key set, and the .sha256 the node's CITY_KEYS_SHA256 is tested against.
        try:
            with open(path, "rb") as f:
                committed = f.read()
            with open(path + ".sha256") as f:
                committed_digest = f.read().split()[0]
        except (OSError, IndexError) as e:
            print("FAILED: cannot read the committed fixture:", e); sys.exit(1)
        if committed != blob:
            print("FAILED: city-signing-keys.bin differs from the rebuild"); sys.exit(1)
        if committed_digest != digest:
            print("FAILED: city-signing-keys.bin.sha256 differs from the rebuild's sha256"); sys.exit(1)
        print("ok, sha256", digest)
    else:
        with open(path, "wb") as f:
            f.write(blob)
        with open(path + ".sha256", "w") as f:
            f.write(f"{digest}  city-signing-keys.bin\n")
        print("wrote", path, len(blob), "bytes, sha256", digest)
