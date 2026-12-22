#!/usr/bin/env python3
"""Story 1.19: an independent check of the compressed-point codec.

Pure Python bignums, no code shared with proof-codec/src/lib.rs (the codec; Story 13.6 moved it out of vbench/). Two parts:

1. Point-level rows, needing nothing built: the identity's one encoding, the k*G vectors, and a refusal for
   each non-canonical point word (x >= p, off-curve x, a stray flag bit, infinity with the sign set). This is
   a second implementation of those canonicity rules for Heiko to compare against the Rust decoder.
2. For each of ../b1, ../b4, ../b16 it compresses the real `out_evm/proof` from the layout `bb
   write_solidity_verifier -t evm` prints (its `loadProof`), checks the result equals the bytes the Rust codec
   wrote (`out_evm/proof.compressed`, which `cargo run --release -- ../bN 300` in vbench/ writes), and decodes
   the Rust bytes back to the upstream proof.

The pairing-point object (the first 8 words) is not sent (D-33 item 2): the encoder requires it to be all zero
and drops it, and the decoder writes 8 zero words in its place.

Not covered here: a scalar >= r and the length check (Rust only, in `codec::tests`).

    ./targets.sh 1 && ./targets.sh 4 && ./targets.sh 16
    (cd vbench && for b in 1 4 16; do cargo run --release -- ../b$b 300; done)
    ./codec_xcheck.py
"""
import hashlib
import os

P = 21888242871839275222246405745257275088696311157297823662689037894645226208583  # BN254 base field
HERE = os.path.dirname(os.path.abspath(__file__))
ZERO = bytes(32)


class Refused(Exception):
    """A non-canonical input; the message is the reason, named as in `codec::Reject::reason`."""


def encode_point(x_word, y_word):
    """Upstream's (x, y) words -> one compressed word. The identity is (0, 0) and encodes as 32 zero bytes."""
    x, y = int.from_bytes(x_word, "big"), int.from_bytes(y_word, "big")
    if x == 0 and y == 0:
        return ZERO
    if x >= P:
        raise Refused("x-not-reduced")
    if y >= P:
        raise Refused("y-not-reduced")
    if (y * y - x ** 3 - 3) % P != 0:
        raise Refused("not-on-curve")
    return (x | ((y & 1) << 255)).to_bytes(32, "big")  # bit 255 = y is odd


def decode_point(word):
    """One compressed word -> upstream's (x, y) words, refusing every non-canonical word."""
    v = int.from_bytes(word, "big")
    sign, spare, x = v >> 255, (v >> 254) & 1, v & ((1 << 254) - 1)
    if spare:
        raise Refused("stray-flag-bits")
    if x >= P:
        raise Refused("x-not-reduced")
    if x == 0:  # the identity's word; the only word with x = 0 that decodes
        if sign:
            raise Refused("infinity-with-sign")
        return ZERO, ZERO
    rhs = (x ** 3 + 3) % P
    y = pow(rhs, (P + 1) // 4, P)  # p = 3 mod 4
    if y * y % P != rhs:
        raise Refused("not-on-curve")
    if (y & 1) != sign:
        y = P - y
    return x.to_bytes(32, "big"), y.to_bytes(32, "big")


def refuses(word, reason):
    try:
        decode_point(word)
    except Refused as e:
        assert str(e) == reason, f"{word.hex()}: refused for {e}, expected {reason}"
        return
    raise AssertionError(f"{word.hex()} decoded; expected {reason}")


def point_rows():
    g = (1).to_bytes(32, "big"), (2).to_bytes(32, "big")
    assert encode_point(*g) == g[0]  # y = 2 is even: no sign
    assert decode_point(g[0]) == g
    neg = g[0], (P - 2).to_bytes(32, "big")  # -G: same x, y odd
    assert encode_point(*neg) == bytes([0x80]) + g[0][1:] and decode_point(encode_point(*neg)) == neg
    # the identity: (0, 0) <-> 32 zero bytes, and no other word decodes to it
    assert encode_point(ZERO, ZERO) == ZERO and decode_point(ZERO) == (ZERO, ZERO)
    refuses(bytes([0x80]) + bytes(31), "infinity-with-sign")
    # (x, 0) and (0, y) are not the identity
    for xw, yw in ((g[0], ZERO), (ZERO, g[1])):
        try:
            encode_point(xw, yw)
        except Refused as e:
            assert str(e) == "not-on-curve"
        else:
            raise AssertionError("(x, 0) or (0, y) encoded")
    # x >= p, with and without the sign
    refuses(P.to_bytes(32, "big"), "x-not-reduced")
    refuses((P + 5).to_bytes(32, "big"), "x-not-reduced")
    refuses(((1 << 254) - 1).to_bytes(32, "big"), "x-not-reduced")
    refuses((P | (1 << 255)).to_bytes(32, "big"), "x-not-reduced")
    # an x with no y: the first x above 1 that is off the curve
    x = 2
    while pow((x ** 3 + 3) % P, (P - 1) // 2, P) == 1:
        x += 1
    refuses(x.to_bytes(32, "big"), "not-on-curve")
    # any bit but the sign above x
    refuses((1 | (1 << 254)).to_bytes(32, "big"), "stray-flag-bits")
    refuses((1 | (1 << 254) | (1 << 255)).to_bytes(32, "big"), "stray-flag-bits")
    # a flipped sign bit is not a refusal: it decodes to the other point
    assert decode_point(bytes([0x80]) + g[0][1:]) == neg
    print("point rows: identity, k*G, x >= p, off-curve, stray flags, infinity with sign: OK")


def point_words(log_n):
    """Word index of each G1 point's x, in wire order, and the total word count."""
    w, xs = 8, []                        # 8 pairing-object words come first
    for _ in range(10):                  # gemini masking, w1-w3, lookup counts, lookup tags, w4, lookup inverses, z_perm, libra[0]
        xs.append(w); w += 2
    w += 1 + 9 * log_n + 42 + 1          # libra sum, univariates, evaluations, libra evaluation
    for _ in range(2):                   # libra[1], libra[2]
        xs.append(w); w += 2
    for _ in range(log_n - 1):           # gemini folds
        xs.append(w); w += 2
    w += log_n + 4                       # gemini evaluations, libra polynomial evaluations
    for _ in range(2):                   # shplonk Q, kzg quotient
        xs.append(w); w += 2
    return xs, w


def main():
    point_rows()
    for b, log_n in ((1, 14), (4, 15), (16, 16)):
        d = f"{HERE}/b{b}/out_evm"
        raw = open(f"{d}/proof", "rb").read()
        rust = open(f"{d}/proof.compressed", "rb").read()
        words = [raw[i:i + 32] for i in range(0, len(raw), 32)]
        xs, total = point_words(log_n)
        assert total == len(words), (total, len(words))
        ys = {x + 1 for x in xs}
        assert all(w == ZERO for w in words[:8]), f"b{b}: a non-zero pairing object cannot be sent"
        comp = []
        for i, w in enumerate(words):
            if i in ys or i < 8:  # a point's y goes with its x; the pairing object is not sent
                continue
            comp.append(encode_point(w, words[i + 1]) if i in xs else w)
        mine = b"".join(comp)
        assert mine == rust, f"b{b}: the Python and Rust encodings differ"
        # decode the Rust bytes independently and rebuild the upstream proof
        out, ci = [ZERO] * 8 + [None] * (len(words) - 8), 0
        for i in range(8, len(words)):
            if i in ys:
                continue
            w = rust[ci * 32:(ci + 1) * 32]; ci += 1
            if i in xs:
                out[i], out[i + 1] = decode_point(w)
            else:
                out[i] = w
        assert b"".join(out) == raw
        print(f"b{b} 2^{log_n}: {len(raw)} B -> {len(mine)} B, python == rust ({hashlib.sha256(mine).hexdigest()[:16]}), "
              f"python decode == upstream proof")
    print("codec cross-check: OK")


if __name__ == "__main__":
    main()
