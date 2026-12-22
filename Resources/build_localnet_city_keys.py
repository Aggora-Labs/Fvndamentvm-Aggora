#!/usr/bin/env python3
"""Story 9.3 (D-129), widened by Story 23.3 (D-844): the LocalNet-ONLY city-key fixture, `city-signing-keys-localnet.bin`.

    python3 build_localnet_city_keys.py                  # write the .bin + .sha256 (about 5 minutes on 8 cores: 28,414 SLH-DSA key generations)
    python3 build_localnet_city_keys.py --verify         # the committed file: length, the .sha256, every Ed25519 half rebuilt (seconds)
    python3 build_localnet_city_keys.py --verify --full  # also rebuild every SLH-DSA half and diff the whole file (the same 5 minutes)

28,414 HYBRID public keys, 64 bytes each (1,818,496 bytes), row `i` = the city at roster position `i`: `ed25519_pk || slh_pk`
(`docs/mechanisms.md` §1.5). UNLIKE the placeholder `city-signing-keys.bin`, the SECRETS of every key here are PUBLISHED, on purpose, so a
private test network can sign an award (`agc_pay`):

    Ed25519 seed of city i   = sha256(b"AGC/v1/localnet-city-key" || i as u32 little-endian)
    SLH-DSA seed material    = the first 48 bytes of sha512(b"AGC/v1/localnet-city-slh" || i as u32 little-endian),
                               read as SK.seed || SK.prf || PK.seed, 16 bytes each (FIPS 205 Algorithm 18)

The SLH-DSA public halves come from a small Rust program, `reference/phase1-math/examples/localnet_city_slh_keys.rs` (Python has no SLH-DSA
library here; the program uses the exact-pinned dev-dependency `slh-dsa` 0.2.0). It is deterministic and runs the cities on every core.

A node uses this set ONLY on `Network::LocalNet` (`city_keys.rs`); TestNet and MainNet keep the placeholder set. Anyone can sign as any city
under these keys, so this set must never be used for anything but a throwaway network.
"""
import hashlib, os, subprocess, sys, tempfile
from cryptography.hazmat.primitives.asymmetric.ed25519 import Ed25519PrivateKey
from cryptography.hazmat.primitives import serialization

HERE = os.path.dirname(os.path.abspath(__file__))
MODEL = os.path.join(HERE, "..", "reference", "phase1-math")
TAG = b"AGC/v1/localnet-city-key"
CITY_COUNT = 28414  # quoted, not defined: the roster size is docs/mechanisms.md §2 (phase1_math::CITY_COUNT); the node refuses a file of any other length
ROW = 64
BIN = os.path.join(HERE, "city-signing-keys-localnet.bin")


def seed(i):
    return hashlib.sha256(TAG + i.to_bytes(4, "little")).digest()


def ed_halves():
    out = []
    for i in range(CITY_COUNT):
        pk = Ed25519PrivateKey.from_private_bytes(seed(i)).public_key()
        out.append(pk.public_bytes(serialization.Encoding.Raw, serialization.PublicFormat.Raw))
    return out


def slh_halves():
    with tempfile.TemporaryDirectory() as d:
        path = os.path.join(d, "slh.bin")
        subprocess.run(
            ["cargo", "run", "--release", "--quiet", "--example", "localnet_city_slh_keys", "--", path],
            cwd=MODEL,
            check=True,
        )
        blob = open(path, "rb").read()
    if len(blob) != CITY_COUNT * 32:
        sys.exit("FAILED: the SLH-DSA program wrote %d bytes" % len(blob))
    return [blob[32 * i : 32 * i + 32] for i in range(CITY_COUNT)]


def join(ed, slh):
    # D-844: each half is distinct across the table, and the two halves of a key differ.
    if len(set(ed)) != CITY_COUNT or len(set(slh)) != CITY_COUNT or any(e == s for e, s in zip(ed, slh)):
        sys.exit("FAILED: each half must be distinct across the table, and differ within a key")
    return b"".join(e + s for e, s in zip(ed, slh))


def main():
    if "--verify" in sys.argv:
        committed = open(BIN, "rb").read()
        digest = hashlib.sha256(committed).hexdigest()
        line = f"{digest}  city-signing-keys-localnet.bin\n"
        ok = len(committed) == CITY_COUNT * ROW and open(BIN + ".sha256").read() == line
        ed = ed_halves()
        ok = ok and all(committed[ROW * i : ROW * i + 32] == ed[i] for i in range(CITY_COUNT))
        if "--full" in sys.argv:
            ok = ok and committed == join(ed, slh_halves())
        print("ok" if ok else "MISMATCH", digest)
        sys.exit(0 if ok else 1)
    data = join(ed_halves(), slh_halves())
    digest = hashlib.sha256(data).hexdigest()
    open(BIN, "wb").write(data)
    open(BIN + ".sha256", "w").write(f"{digest}  city-signing-keys-localnet.bin\n")
    print(digest)


if __name__ == "__main__":
    main()
