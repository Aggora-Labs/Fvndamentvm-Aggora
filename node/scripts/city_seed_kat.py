#!/usr/bin/env python3
"""Story 6.7a (D-921 (a)): the INDEPENDENT check of the city-key derivation (`agc_node::city_ceremony::derive_city_material`).

    python3 -I node/scripts/city_seed_kat.py            # print the known answers, one line per (network, city)
    python3 -I node/scripts/city_seed_kat.py --check     # print them and fail unless they are the literals this file and the Rust test pin

The derivation (Boundaries of the story's spec), for a network `N` in {testnet, mainnet}, a 32-byte master and a city index `i`:

    ed_seed       = SHA-512("AGC/v1/<N>-city-ed"  || master || i as u32 little-endian)[ :32]
    slh_material  = SHA-512("AGC/v1/<N>-city-slh" || master || i as u32 little-endian)[ :48]   (SK.seed || SK.prf || PK.seed, 16 bytes each)
    public key    = Ed25519 public key of ed_seed (32 bytes) || SLH-DSA-SHA2-128s public key of slh_material (PK.seed || PK.root, 32 bytes)

Everything here is the Python standard library: SHA-512 by `hashlib`, Ed25519 by the RFC 8032 reference arithmetic below, and SLH-DSA-SHA2-128s key
generation by FIPS 205 Algorithms 5, 6, 9 and 18 (the SHA-2 instantiation of category 1: PRF, F, H and T_l are all SHA-256 over
`PK.seed || 0^48 || compressed ADRS || ...`). It shares no code with the node, `slh-dsa` or `fips205`, so a derivation that agrees here is not the
node agreeing with itself. `--check` first proves THIS file's two primitives on their own: RFC 8032 section 7.1 test 1 for Ed25519, and, for SLH-DSA, the
committed LocalNet table (`Resources/city-signing-keys-localnet.bin`, whose SLH-DSA halves the Rust `slh-dsa` crate made): cities 0 and 7,103 are rebuilt
here from the published LocalNet seed material and must equal the committed bytes. The master used is the 32 ASCII bytes `AGC-WORTHLESS-CITY-SEED-MASTER-1`: PUBLISHED, worthless, and
never a real seed (D-921 (b): its form is on the release-binary grep's list). `[CANDIDATE]`; nothing here clears I-9.
"""
import hashlib
import os
import sys

MASTER = b"AGC-WORTHLESS-CITY-SEED-MASTER-1"
CITIES = (0, 1, 7103, 28413)
NETWORKS = ("testnet", "mainnet")
HERE = os.path.dirname(os.path.abspath(__file__))
LOCALNET_TABLE = os.path.join(HERE, "..", "..", "Resources", "city-signing-keys-localnet.bin")


def le32(i):
    return i.to_bytes(4, "little")


def material(network, master, city):
    ed = hashlib.sha512(b"AGC/v1/%s-city-ed" % network.encode() + master + le32(city)).digest()[:32]
    slh = hashlib.sha512(b"AGC/v1/%s-city-slh" % network.encode() + master + le32(city)).digest()[:48]
    return ed, slh


# ---- Ed25519 public key (RFC 8032 section 5.1.5) --------------------------------------------------------------------------------------
P = 2**255 - 19
D = -121665 * pow(121666, P - 2, P) % P
Q = 2**252 + 27742317777372353535851937790883648493


def _recover_x(y, sign):
    x2 = (y * y - 1) * pow(D * y * y + 1, P - 2, P) % P
    x = pow(x2, (P + 3) // 8, P)
    if (x * x - x2) % P != 0:
        x = x * pow(2, (P - 1) // 4, P) % P
    if (x * x - x2) % P != 0:
        raise ValueError("no square root")
    return P - x if (x & 1) != sign else x


_GY = 4 * pow(5, P - 2, P) % P
G = (_recover_x(_GY, 0), _GY, 1, _recover_x(_GY, 0) * _GY % P)


def _add(a, b):
    a1 = (a[1] - a[0]) * (b[1] - b[0]) % P
    b1 = (a[1] + a[0]) * (b[1] + b[0]) % P
    c1 = 2 * a[3] * b[3] * D % P
    d1 = 2 * a[2] * b[2] % P
    e, f, g, h = b1 - a1, d1 - c1, d1 + c1, b1 + a1
    return (e * f % P, g * h % P, f * g % P, e * h % P)


def _mul(s, point):
    result = (0, 1, 1, 0)
    while s > 0:
        if s & 1:
            result = _add(result, point)
        point = _add(point, point)
        s >>= 1
    return result


def ed25519_public(seed):
    h = bytearray(hashlib.sha512(seed).digest()[:32])
    h[0] &= 248
    h[31] &= 127
    h[31] |= 64
    x, y, z, _ = _mul(int.from_bytes(h, "little"), G)
    zi = pow(z, P - 2, P)
    x, y = x * zi % P, y * zi % P
    return (y | ((x & 1) << 255)).to_bytes(32, "little")


# ---- SLH-DSA-SHA2-128s key generation (FIPS 205, Algorithm 18; n = 16, w = 16, len = 35, h' = 9, d = 7) --------------------------------
N, W, LEN, HP, D_LAYERS = 16, 16, 35, 9, 7
WOTS_HASH, WOTS_PK, TREE, WOTS_PRF = 0, 1, 2, 5


def _adrs_c(layer, tree_hi, tree_lo, typ, w5, w6, w7):
    # layer (1 byte) || tree address (last 8 bytes) || type (1 byte) || the three trailing words (12 bytes) = 22 bytes
    return bytes([layer & 0xFF]) + tree_hi.to_bytes(4, "big") + tree_lo.to_bytes(4, "big") + bytes([typ & 0xFF]) + \
        w5.to_bytes(4, "big") + w6.to_bytes(4, "big") + w7.to_bytes(4, "big")


def _hash(pk_seed, adrs_c, *parts):
    return hashlib.sha256(pk_seed + bytes(64 - N) + adrs_c + b"".join(parts)).digest()[:N]


def _chain(x, start, steps, pk_seed, layer, keypair, chain):
    tmp = x
    for j in range(start, start + steps):
        tmp = _hash(pk_seed, _adrs_c(layer, 0, 0, WOTS_HASH, keypair, chain, j), tmp)
    return tmp


def _wots_pk(sk_seed, pk_seed, layer, keypair):
    parts = []
    for i in range(LEN):
        sk = _hash(pk_seed, _adrs_c(layer, 0, 0, WOTS_PRF, keypair, i, 0), sk_seed)
        parts.append(_chain(sk, 0, W - 1, pk_seed, layer, keypair, i))
    return _hash(pk_seed, _adrs_c(layer, 0, 0, WOTS_PK, keypair, 0, 0), *parts)


def _xmss_node(sk_seed, pk_seed, layer, index, height):
    if height == 0:
        return _wots_pk(sk_seed, pk_seed, layer, index)
    left = _xmss_node(sk_seed, pk_seed, layer, 2 * index, height - 1)
    right = _xmss_node(sk_seed, pk_seed, layer, 2 * index + 1, height - 1)
    return _hash(pk_seed, _adrs_c(layer, 0, 0, TREE, 0, height, index), left, right)


def slh_public(material48):
    sk_seed, _sk_prf, pk_seed = material48[:16], material48[16:32], material48[32:48]
    root = _xmss_node(sk_seed, pk_seed, D_LAYERS - 1, 0, HP)
    return pk_seed + root


def public_key(network, master, city):
    ed, slh = material(network, master, city)
    return ed25519_public(ed), slh_public(slh)


def known_answers():
    rows = []
    for network in NETWORKS:
        for city in CITIES:
            ed, slh = material(network, MASTER, city)
            ed_pub, slh_pub = ed25519_public(ed), slh_public(slh)
            rows.append((network, city, (ed + slh).hex(), ed_pub.hex(), slh_pub.hex()))
    return rows


def prove_primitives():
    # RFC 8032 section 7.1, test 1.
    seed = bytes.fromhex("9d61b19deffd5a60ba844af492ec2cc44449c5697b326919703bac031cae7f60")
    assert ed25519_public(seed).hex() == "d75a980182b10ab7d54bfed3c964073a0ee172f3daa62325af021a68f707511a", "Ed25519 does not match RFC 8032 test 1"
    # The committed LocalNet table: its SLH-DSA halves were made by the Rust `slh-dsa` crate from the published seed material.
    with open(LOCALNET_TABLE, "rb") as f:
        table = f.read()
    for city in (0, 7103):
        slh48 = hashlib.sha512(b"AGC/v1/localnet-city-slh" + le32(city)).digest()[:48]
        ed32 = hashlib.sha256(b"AGC/v1/localnet-city-key" + le32(city)).digest()
        row = table[64 * city:64 * city + 64]
        assert ed25519_public(ed32) == row[:32], "Ed25519 half of LocalNet city %d" % city
        assert slh_public(slh48) == row[32:], "SLH-DSA half of LocalNet city %d" % city


# The literals the Rust test `story_6_7a_the_derivation_known_answers_hold_for_both_tag_sets` pins, each (80 bytes of material, Ed25519 half, SLH-DSA half) in hex.
PINNED = {
    ("testnet", 0): (
        "4e73442cc3afdd7a704cf21834f06919a369b9f51f340c61054519c6450c452545efa8e8505d7336acbcc3fa5c86e40866fcfbad0f141df05ad446d6978822940ff9a91338cd3757ffde48488161f3a1",
        "4e70f9dadf534b4e4cd0b56c8d49a060aa0d18b9113d45648ad41d01a6a82cef",
        "0ff9a91338cd3757ffde48488161f3a1722f4f34dc6828bfe21967bf97299ea1",
    ),
    ("testnet", 1): (
        "a4cec0ad9e4320a7c44e3a5ac9b75356c0ce1fde2e68360e3bf6809f8bc05d05c7c2e647b574f84dde28723cb43a7459f16960a7375a74595317a1fa208cfe3c7375143f12d5c18dda6de86ac7cef840",
        "987f24686b3341f1446c530726c9e8604655ccf804d02fcf35c5590f69e6ea37",
        "7375143f12d5c18dda6de86ac7cef840d839f55e0921ea87e888c1f3bc43a2f2",
    ),
    ("testnet", 7103): (
        "4dfa321172e311e05f41463a3e51217c936c3b865f61953dcec06dae533294fd421d3c0bddbe7854234cdaf589afa025aab714825a805d35deeb387b18fd549733e70190d4c0119a2fcf6c2c9613acf8",
        "20a250e3bc00b43e05f6cb39ad7d4211e26180842de3dad75f73d17912979085",
        "33e70190d4c0119a2fcf6c2c9613acf80e08c0a4296f0bbd8f9340292e144d95",
    ),
    ("testnet", 28413): (
        "412c7bdb18b20dbad593a42b3796e63e297dd5ad2455305b30d4d9244235d42398fce5eb1e5b4e500c89d97331deffc6823c52902180c6e3e2ea168d86f71e7b47bbf5783c8f82cf3b5bd086d079a420",
        "728b522f1359dd76c6102242f26d2dbf17e53c063299aa3287c1170caf05b003",
        "47bbf5783c8f82cf3b5bd086d079a4203d29af6705dc273cd06349123505f1e3",
    ),
    ("mainnet", 0): (
        "e1a19f7c753fbc77262d6521fda47dd13dfd6baff9a633c92cc6467f94890082b94ed2a19f3f9fde763b61ed63a278b006113b76c1f755a02c232d939844c3e6dca4564af7bac5732c6c872122c106a3",
        "516afba416449ff3199b8a37a103082d498a772351161bf6c163a5f1d5f76ad4",
        "dca4564af7bac5732c6c872122c106a30166b7975fa5c2651497597583ec62ef",
    ),
    ("mainnet", 1): (
        "cd428c9ad075995cae95e1d2d3cdf473a72af936617848d4b67b6d21b3aacfd58ee6b1d0fbd0e010f6a91765c3fef4c686f29711856f7034dd6103be74a17556c94c6cd6da9c14e5a6fd790d45aad8d6",
        "4177903ed313a34c65605aded9bab536c55992b35ac88bf5e323620fd714a764",
        "c94c6cd6da9c14e5a6fd790d45aad8d6188dbee7ae5bab99dccf2383be7b63aa",
    ),
    ("mainnet", 7103): (
        "ffa5418aff085676ab52644cae48ac6133c85aeb8996c4463468928216c75d52d08e67aef8136425258e28b1dbb17354c80f7a4aa5757af436aca1db86a3215987f4e958f02f28dbbba97e8079acef5c",
        "000adc017d251435f5af02c400b6a61d287a539d98a7c2e2375d1e5f96d6c766",
        "87f4e958f02f28dbbba97e8079acef5c014b661530a2a256a6f589b8127bc93f",
    ),
    ("mainnet", 28413): (
        "315ec29771713f3779c9193ecccfbc14647d859f870ceaaabe5d5875260ba3c5deb3c4faea5c069ee6d1cb5d25b0c739468d3dfa79695a15c85be93e69eabf330e2350c59b827962f2f5d014a4945cbd",
        "2fee2926e4aeb7f7f36b94398253f2f2b51a62fba9f8f567343726b4b8b559c8",
        "0e2350c59b827962f2f5d014a4945cbdca0ca0536ee4f0fc4175cd5fdf55cf68",
    ),
}


def main():
    check = "--check" in sys.argv
    if check:
        prove_primitives()
    rows = known_answers()
    for network, city, mat, ed_pub, slh_pub in rows:
        print("%s %d material=%s ed_public=%s slh_public=%s" % (network, city, mat, ed_pub, slh_pub))
    if check:
        if not PINNED:
            sys.exit("FAILED: this file pins no literals yet")
        for network, city, mat, ed_pub, slh_pub in rows:
            want = PINNED.get((network, city))
            if want != (mat, ed_pub, slh_pub):
                sys.exit("FAILED: %s city %d is not the pinned known answer" % (network, city))
        # The two networks never give one key (D-921 (a)).
        for city in CITIES:
            a = [r for r in rows if r[0] == "testnet" and r[1] == city][0]
            b = [r for r in rows if r[0] == "mainnet" and r[1] == city][0]
            assert a[3] != b[3] and a[4] != b[4] and a[2][:64] != b[2][:64], "a network gave another network's key"
        print("ok: %d known answers, both tag sets, both halves; the primitives match RFC 8032 and the committed LocalNet table" % len(rows))


if __name__ == "__main__":
    main()
