#!/usr/bin/env python3
"""Replays the Keccak transcript of AGC's committed canary proof, from its compressed wire form alone, and tests which proof words a
node could compute instead of receive. Order and formulas are read from `bb write_solidity_verifier -t evm` (ZKTranscriptLib,
verifySumcheck, computeNextTargetSum). VK hash is that verifier's VK_HASH. Needs pycryptodome. A measurement on ONE proof, not a review."""
import pathlib, sys
from Crypto.Hash import keccak
root = pathlib.Path(__file__).resolve().parents[2] / "circuits/payment/vk"
d = (root / "agc_payment.canary").read_bytes()
VK_HASH = int(sys.argv[1], 16) if len(sys.argv) > 1 else 0x2f4211ff6b7bc7e9f8bcc7e3545a6ac90a5ac7d14a941dc3926df3582748977d
R = 0x30644e72e131a029b85045b68181585d2833e84879b9709143e1f593f0000001
Q = 0x30644e72e131a029b85045b68181585d97816a916871ca8d3c208c16d87cfd47
LOG_N, UNI, ENT = 13, 9, 42
words = [int.from_bytes(d[i:i+32], "big") for i in range(0, len(d), 32)]
pi, w = words[:12], words[12:]

def point(word):
    if word == 0: return (0, 0)
    x = word & ((1 << 254) - 1)
    y = pow((x*x*x + 3) % Q, (Q + 1) // 4, Q)
    assert y*y % Q == (x*x*x + 3) % Q
    if (y & 1) != (word >> 255): y = Q - y
    return (x, y)

def H(vals):
    h = keccak.new(digest_bits=256); h.update(b"".join(int(v).to_bytes(32, "big") for v in vals))
    return int.from_bytes(h.digest(), "big") % R

lo = lambda c: c & ((1 << 127) - 1)
o = 0
mask, w1, w2, w3, counts, tags, w4, inv, zperm, libra0 = [point(w[o + i]) for i in range(10)]; o += 10
libra_sum = w[o]; o += 1
uni = [w[o + i*UNI : o + (i+1)*UNI] for i in range(LOG_N)]; o += UNI * LOG_N
evals = w[o : o + ENT]; o += ENT

c = H([VK_HASH] + pi + [0]*8 + list(mask) + list(w1) + list(w2) + list(w3))
c = H([c] + list(counts) + list(tags) + list(w4))
c = H([c] + list(inv) + list(zperm))
c = H([c])  # gate challenges
c = H([c] + list(libra0) + [libra_sum]); libra_ch = lo(c)

def lagrange_eval(g, x):
    tot = 0
    for i, y in enumerate(g):
        n, de = 1, 1
        for j in range(len(g)):
            if j != i: n = n * (x - j) % R; de = de * (i - j) % R
        tot = (tot + y * n * pow(de, -1, R)) % R
    return tot

target = libra_ch * libra_sum % R
us, ok = [], 0
for g in uni:
    if (g[0] + g[1]) % R == target: ok += 1
    c = H([c] + g); u = lo(c); us.append(u)
    target = lagrange_eval(g, u)
print(f"rounds where g(0)+g(1) equals the target, from wire bytes alone: {ok} of {LOG_N} (so {ok*32} B of g(1) is derivable)")

NAMES = "Q_M Q_C Q_L Q_R Q_O Q_4 Q_LOOKUP Q_ARITH Q_RANGE Q_ELLIPTIC Q_MEMORY Q_NNF Q_P2_EXT Q_P2_INT SIGMA_1 SIGMA_2 SIGMA_3 SIGMA_4 ID_1 ID_2 ID_3 ID_4 TABLE_1 TABLE_2 TABLE_3 TABLE_4 LAGRANGE_FIRST LAGRANGE_LAST".split()
ev = {n: evals[1 + i] for i, n in enumerate(NAMES)}
# Fixed polynomials with a closed form. bb's multilinear convention: bit i of the row index pairs with u_i.
first = 1
for u in us: first = first * (1 - u) % R
print("LAGRANGE_FIRST == prod(1-u_i):", first == ev["LAGRANGE_FIRST"])
def id_guess(k):  # id_k[row] = row + k*N (candidates tried below)
    s = sum(pow(2, i, R) * u for i, u in enumerate(us)) % R
    return (s + k * (1 << LOG_N)) % R
for name, k in (("ID_1", 0), ("ID_2", 1), ("ID_3", 2), ("ID_4", 3)):
    print(f"{name} == row + {k}*N evaluated at u:", id_guess(k) == ev[name])
nz = [n for n in NAMES if ev[n] != 0]
print(f"precomputed evaluations: {len(NAMES)}; zero {len(NAMES)-len(nz)} ({(len(NAMES)-len(nz))*32} B); non-zero {len(nz)} ({len(nz)*32} B)")

# Which row does each Lagrange selector mark? Search all rows, both bit orders.
def row_val(r, us_):
    v = 1
    for i, u in enumerate(us_): v = v * (u if (r >> i) & 1 else 1 - u) % R
    return v
for nm in ("LAGRANGE_FIRST", "LAGRANGE_LAST"):
    for label, seq in (("low-bit-first", us), ("high-bit-first", us[::-1])):
        hits = [r for r in range(1 << LOG_N) if row_val(r, seq) == ev[nm]]
        print(f"{nm} ({label}): marks row(s) {hits[:4]}")
s = sum(pow(2, i, R) * u for i, u in enumerate(us)) % R
print("ID_2-ID_1 == N:", (ev["ID_2"] - ev["ID_1"]) % R == (1 << LOG_N), " ID_3-ID_2 == N:", (ev["ID_3"] - ev["ID_2"]) % R == (1 << LOG_N), " ID_1 == s:", ev["ID_1"] == s)
print("ID_2-ID_1 (hex, low 40 bits):", hex((ev["ID_2"] - ev["ID_1"]) % R)[-12:], " ID_1 - s:", hex((ev["ID_1"] - s) % R)[:18])
