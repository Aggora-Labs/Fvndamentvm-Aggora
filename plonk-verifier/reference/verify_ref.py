#!/usr/bin/env python3
"""Story 18.21, criterion 3: a SECOND ORACLE for AGC's PLONK payment proofs that shares no code with gnark or arkworks. `[CANDIDATE]`; not external review (I-9).

Written from plonk-verifier/README.md (the 512 B layout, the legal-encoding table, the transcript table, the linearisation, the one pairing equation and the
deterministic lambda AGC-PLONK-BATCH-V1), NOT from src/verify.rs. Its own BN254: the base field, the quadratic extension, the degree-12 extension as one
polynomial ring (w^12 - 18 w^6 + 82, the "flat" representation), the curve and its twist, and the optimal ate pairing. The standard library only (hashlib
for SHA-256). Speed does not matter: a pairing check takes about a second. NEVER built into anything (a test says so): the Rust tests spawn it as a child.

    python3 verify_ref.py --self-check     known answers that need no key and no proof (bilinearity, e^r = 1, the generators on their curves and in their
                                           subgroups, the twist, a square root in Fq2, SHA-256 of the empty message); run it FIRST, before any verdict is believed
    python3 verify_ref.py --serve          one command per line on stdin, one reply per line on stdout:
        key <id> <n_inputs> <path>         read a gnark v0.16.4 verifying key (version 1) for a statement of n_inputs public inputs -> `ok` or `reject:Key:<why>`
        verify <id> <proof hex|-> <inputs hex,comma|->   -> `accept`, `reject:AlgebraicRelation`, `reject:OpeningCheck`, or `reject:<structural reason>`

A verdict is `accept` or `reject:<name>`; the names AlgebraicRelation and OpeningCheck are those of the README and are compared exactly, every other refusal
compares as `reject` only (the Rust tests reduce both sides the same way). A difference between this file and BOTH other verifiers is a finding about this
file; a difference with ONE of them is a finding (R6).
"""
import hashlib
import sys

# ---- the numbers (BN254; README "The start gate" and the curve's own definition) --------------------------------------------------------------------------
P = 21888242871839275222246405745257275088696311157297823662689037894645226208583  # the base field
R = 21888242871839275222246405745257275088548364400416034343698204186575808495617  # the group order, the scalar field
ATE_LOOP_COUNT = 29793968203157093288  # 6x + 2, x = 4965661367192848881
LOG_ATE_LOOP_COUNT = 63
LINES_LEN = 2 * 2 * 66 * 128  # gnark's pairing-line cache in the key: skipped by length (README "What differs" item 4)


def inv(a):
    a %= P
    if a == 0:
        raise ZeroDivisionError("inverse of zero in Fq")
    return pow(a, P - 2, P)


def fq_sqrt(a):
    """A square root in Fq (p = 3 mod 4), or None."""
    a %= P
    s = pow(a, (P + 1) // 4, P)
    return s if s * s % P == a else None


def fq_largest(y):
    """gnark's "lexicographically largest": y > (p - 1) / 2."""
    return y % P > (P - 1) // 2


# ---- polynomial extension fields: Fq2 = Fq[i]/(i^2 + 1), Fq12 = Fq[w]/(w^12 - 18 w^6 + 82) ------------------------------------------------------------------
def _trim(a):
    a = [x % P for x in a]
    while len(a) > 1 and a[-1] == 0:
        a.pop()
    return a


def _pmul(a, b):
    out = [0] * (len(a) + len(b) - 1)
    for i, x in enumerate(a):
        if x:
            for j, y in enumerate(b):
                out[i + j] += x * y
    return _trim(out)


def _psub(a, b):
    n = max(len(a), len(b))
    return _trim([(a[i] if i < len(a) else 0) - (b[i] if i < len(b) else 0) for i in range(n)])


def _pdivmod(a, b):
    a, b = _trim(a), _trim(b)
    if len(b) == 1 and b[0] == 0:
        raise ZeroDivisionError("polynomial division by zero")
    if len(a) < len(b):
        return [0], a
    lead = inv(b[-1])
    a = a[:]
    q = [0] * (len(a) - len(b) + 1)
    for i in range(len(a) - len(b), -1, -1):
        c = a[i + len(b) - 1] * lead % P
        q[i] = c
        if c:
            for j in range(len(b)):
                a[i + j] = (a[i + j] - c * b[j]) % P
    return _trim(q), _trim(a[: len(b) - 1] or [0])


def _pinv(a, m):
    """The inverse of a modulo m (m irreducible) by the extended Euclidean algorithm: s0 * a = r0 (mod m) throughout."""
    r0, r1 = _trim(m), _trim(a)
    if len(r1) == 1 and r1[0] == 0:
        raise ZeroDivisionError("inverse of zero in an extension field")
    s0, s1 = [0], [1]
    while not (len(r1) == 1 and r1[0] == 0):
        q, r = _pdivmod(r0, r1)
        r0, r1 = r1, r
        s0, s1 = s1, _psub(s0, _pmul(q, s1))
    assert len(r0) == 1 and r0[0] != 0, "the modulus is not irreducible"
    c = inv(r0[0])
    _, s = _pdivmod([x * c for x in s0], m)
    return s


class FQP:
    """An element of Fq[x]/(x^d + sum MOD[i] x^i): `coeffs` low degree first."""

    DEG = 0
    MOD = []  # MOD[i] is the coefficient of x^i in the modulus; the modulus is monic of degree DEG

    def __init__(self, coeffs):
        c = [int(x) % P for x in coeffs]
        assert len(c) == self.DEG, "wrong number of coefficients"
        self.c = c

    @classmethod
    def one(cls):
        return cls([1] + [0] * (cls.DEG - 1))

    @classmethod
    def zero(cls):
        return cls([0] * cls.DEG)

    @classmethod
    def of(cls, n):
        return cls([n] + [0] * (cls.DEG - 1))

    def _wrap(self, o):
        return o if isinstance(o, FQP) else self.of(o)

    def __add__(self, o):
        o = self._wrap(o)
        return type(self)([x + y for x, y in zip(self.c, o.c)])

    __radd__ = __add__

    def __sub__(self, o):
        o = self._wrap(o)
        return type(self)([x - y for x, y in zip(self.c, o.c)])

    def __rsub__(self, o):
        return self._wrap(o) - self

    def __neg__(self):
        return type(self)([-x for x in self.c])

    def __mul__(self, o):
        if isinstance(o, int):
            return type(self)([x * o for x in self.c])
        d = self.DEG
        b = [0] * (2 * d - 1)
        for i, x in enumerate(self.c):
            if x:
                for j, y in enumerate(o.c):
                    b[i + j] += x * y
        for top in range(2 * d - 2, d - 1, -1):  # x^d = -sum MOD[i] x^i
            t = b[top]
            if t:
                for i, m in enumerate(self.MOD):
                    if m:
                        b[top - d + i] -= t * m
        return type(self)(b[:d])

    __rmul__ = __mul__

    def inv(self):
        return type(self)((_pinv(self.c, self.MOD + [1]) + [0] * self.DEG)[: self.DEG])

    def __truediv__(self, o):
        if isinstance(o, int):
            return self * inv(o)
        return self * o.inv()

    def __rtruediv__(self, o):
        return self._wrap(o) * self.inv()

    def __pow__(self, e):
        out, base = self.one(), self
        while e > 0:
            if e & 1:
                out = out * base
            base = base * base
            e >>= 1
        return out

    def __eq__(self, o):
        return isinstance(o, FQP) and type(o) is type(self) and self.c == o.c

    def __hash__(self):
        return hash(tuple(self.c))

    def is_zero(self):
        return all(x == 0 for x in self.c)

    def __repr__(self):
        return "%s(%s)" % (type(self).__name__, self.c)


class FQ2(FQP):
    DEG = 2
    MOD = [1, 0]  # i^2 + 1


class FQ12(FQP):
    DEG = 12
    MOD = [82, 0, 0, 0, 0, 0, -18 % P, 0, 0, 0, 0, 0]  # w^12 - 18 w^6 + 82


def fq2_sqrt(a):
    """A square root of a = a0 + a1 i in Fq2, or None (the norm method; every answer is checked by squaring)."""
    a0, a1 = a.c
    cands = []
    if a1 == 0:
        s = fq_sqrt(a0)
        if s is not None:
            cands.append(FQ2([s, 0]))
        s = fq_sqrt(-a0)
        if s is not None:
            cands.append(FQ2([0, s]))
    else:
        lam = fq_sqrt(a0 * a0 + a1 * a1)
        if lam is not None:
            for delta in ((a0 + lam) * inv(2), (a0 - lam) * inv(2)):
                x0 = fq_sqrt(delta)
                if x0 is not None and x0 != 0:
                    cands.append(FQ2([x0, a1 * inv(2 * x0)]))
    for c in cands:
        if c * c == a:
            return c
    return None


def fq2_largest(y):
    """The rule of the key's G2 sign flag (README key table, gnark): the imaginary part decides, the real part when it is zero."""
    return fq_largest(y.c[0]) if y.c[1] == 0 else fq_largest(y.c[1])


# ---- the curves: G1 over Fq (y^2 = x^3 + 3), G2 over Fq2 (y^2 = x^3 + 3/(9+i)); None is the identity --------------------------------------------------------
B2 = FQ2([3, 0]) / FQ2([9, 1])
B12 = FQ12.of(3)
G1_GEN = (1, 2)
G2_GEN = (
    FQ2([10857046999023057135944570762232829481370756359578518086990519993285655852781, 11559732032986387107991004021392285783925812861821192530917403151452391805634]),
    FQ2([8495653923123431417604973247489272438418190587263600148770280649306958101930, 4082367875863433681332203403145435568316851327593401208105741076214120093531]),
)


def g1_on_curve(p):
    return p is None or (p[1] * p[1] - p[0] ** 3 - 3) % P == 0


def g1_add(a, b):
    if a is None:
        return b
    if b is None:
        return a
    (x1, y1), (x2, y2) = a, b
    if x1 == x2:
        if (y1 + y2) % P == 0:
            return None
        m = 3 * x1 * x1 * inv(2 * y1) % P
    else:
        m = (y2 - y1) * inv(x2 - x1) % P
    x3 = (m * m - x1 - x2) % P
    return (x3, (m * (x1 - x3) - y1) % P)


def g1_neg(a):
    return None if a is None else (a[0], (-a[1]) % P)


def g1_mul(a, k):
    k %= R
    out = None
    while k:
        if k & 1:
            out = g1_add(out, a)
        a = g1_add(a, a)
        k >>= 1
    return out


def g1_msm(pairs):
    out = None
    for pt, k in pairs:
        out = g1_add(out, g1_mul(pt, k))
    return out


def g1_raw(p):
    """gnark's Marshal (RawBytes): x || y, 64 bytes big-endian; the identity is 64 zero bytes (README, transcript)."""
    if p is None:
        return bytes(64)
    return p[0].to_bytes(32, "big") + p[1].to_bytes(32, "big")


def ec_add(a, b, b_coeff=None):
    """Affine addition on any of the curves over an FQP field (G2 over Fq2, the twisted image over Fq12)."""
    if a is None:
        return b
    if b is None:
        return a
    (x1, y1), (x2, y2) = a, b
    if x1 == x2:
        if (y1 + y2).is_zero():
            return None
        m = (x1 * x1 * 3) / (y1 * 2)
    else:
        m = (y2 - y1) / (x2 - x1)
    x3 = m * m - x1 - x2
    return (x3, m * (x1 - x3) - y1)


def ec_mul(a, k):
    out = None
    while k:
        if k & 1:
            out = ec_add(out, a)
        a = ec_add(a, a)
        k >>= 1
    return out


def ec_on_curve(p, b):
    return p is None or p[1] * p[1] - p[0] * p[0] * p[0] == b


# ---- the optimal ate pairing (the Fq12 image of the twist; Miller loop, two Frobenius lines, the final exponentiation) ---------------------------------------
W = FQ12([0, 1] + [0] * 10)


def twist(q):
    """G2 over Fq2 into E(Fq12): a + b i -> (a - 9 b) + b w^6 (w^6 = 9 + i), then x * w^2, y * w^3."""
    if q is None:
        return None
    x, y = q
    nx = FQ12([x.c[0] - 9 * x.c[1]] + [0] * 5 + [x.c[1]] + [0] * 5)
    ny = FQ12([y.c[0] - 9 * y.c[1]] + [0] * 5 + [y.c[1]] + [0] * 5)
    return (nx * W ** 2, ny * W ** 3)


def cast_g1(p):
    return None if p is None else (FQ12.of(p[0]), FQ12.of(p[1]))


def linefunc(p1, p2, t):
    """The line through p1 and p2 (the tangent if they are equal), evaluated at t."""
    (x1, y1), (x2, y2), (xt, yt) = p1, p2, t
    if x1 != x2:
        m = (y2 - y1) / (x2 - x1)
        return m * (xt - x1) - (yt - y1)
    if y1 == y2:
        m = (x1 * x1 * 3) / (y1 * 2)
        return m * (xt - x1) - (yt - y1)
    return xt - x1


def miller_loop(q, p):
    """q: a twisted G2 point in E(Fq12); p: a G1 point cast into Fq12. Without the final exponentiation."""
    if q is None or p is None:
        return FQ12.one()
    r, f = q, FQ12.one()
    for i in range(LOG_ATE_LOOP_COUNT, -1, -1):
        f = f * f * linefunc(r, r, p)
        r = ec_add(r, r)
        if ATE_LOOP_COUNT & (1 << i):
            f = f * linefunc(r, q, p)
            r = ec_add(r, q)
    q1 = (q[0] ** P, q[1] ** P)
    nq2 = (q1[0] ** P, -(q1[1] ** P))
    f = f * linefunc(r, q1, p)
    r = ec_add(r, q1)
    f = f * linefunc(r, nq2, p)
    return f


FINAL_EXP = (P ** 12 - 1) // R


def pairing(q, p):
    return miller_loop(twist(q), cast_g1(p)) ** FINAL_EXP


def pairing_product_is_one(pairs):
    """prod e(p_i, q_i) == 1, with one final exponentiation. pairs: [(G1 point, G2 point)]."""
    f = FQ12.one()
    for p, q in pairs:
        f = f * miller_loop(twist(q), cast_g1(p))
    return f ** FINAL_EXP == FQ12.one()


# ---- the codec (README "The start gate: the frozen legal-encoding table") ---------------------------------------------------------------------------------
class Refused(Exception):
    pass


POINT_OFFSETS = [0, 32, 64, 96, 128, 160, 192, 224, 448]  # LRO[0..3], Z, H[0..3], BatchedOpening.H, ShiftedOpening.H
SCALAR_OFFSETS = [256, 288, 320, 352, 384, 416, 480]  # claimed[0..6] (linearised, l, r, o, s1, s2), ShiftedOpening.claimed


def decode_g1(b, allow_identity):
    flags = b[0] & 0xC0
    if flags == 0x00:
        raise Refused("PointUncompressed")
    rest = bytes([b[0] & 0x3F]) + b[1:]
    if flags == 0x40:
        if not allow_identity:
            raise Refused("PointIdentity")
        if any(rest):
            raise Refused("PointXNotCanonical")
        return None
    x = int.from_bytes(rest, "big")
    if x >= P:
        raise Refused("PointXNotCanonical")
    y = fq_sqrt(x ** 3 + 3)
    if y is None:
        raise Refused("PointNotOnCurve")
    want_largest = flags == 0xC0
    if fq_largest(y) != want_largest:
        y = (-y) % P
    if fq_largest(y) != want_largest:
        raise Refused("PointSignFlag")
    pt = (x, y)
    if not g1_on_curve(pt):
        raise Refused("PointNotOnCurve")
    return pt  # cofactor 1: on the curve is in the group


def decode_scalar(b):
    v = int.from_bytes(b, "big")
    if v >= R:
        raise Refused("ScalarNotCanonical")
    return v


def decode_proof(b):
    if len(b) != 512:
        raise Refused("ProofLength")
    pts = [decode_g1(b[o:o + 32], False) for o in POINT_OFFSETS]
    scs = [decode_scalar(b[o:o + 32]) for o in SCALAR_OFFSETS]
    return {"lro": pts[0:3], "z": pts[3], "h": pts[4:7], "hb": pts[7], "hs": pts[8], "claimed": scs[0:6], "zu": scs[6]}


def decode_g2(b):
    flags = b[0] & 0xC0
    if flags not in (0x80, 0xC0):
        raise Refused("Key:G2 flags")
    a1 = int.from_bytes(bytes([b[0] & 0x3F]) + b[1:32], "big")  # gnark writes X.A1 || X.A0, the flags in the top of A1
    a0 = int.from_bytes(b[32:64], "big")
    if a1 >= P or a0 >= P:
        raise Refused("Key:G2 coordinate not canonical")
    x = FQ2([a0, a1])
    y = fq2_sqrt(x * x * x + B2)
    if y is None:
        raise Refused("Key:G2 not on the twist")
    want = flags == 0xC0
    if fq2_largest(y) != want:
        y = -y
    if fq2_largest(y) != want:
        raise Refused("Key:G2 sign")
    q = (x, y)
    if not ec_on_curve(q, B2) or ec_mul(q, R) is not None:
        raise Refused("Key:G2 not in the subgroup")
    return q


class Key:
    pass


def read_key(data, n_inputs):
    """gnark v0.16.4's VerifyingKey.WriteTo, version 1 (README "What differs" item 5 and the key layout of the codec)."""
    off = [0]

    def take(n):
        if len(data) - off[0] < n:
            raise Refused("Key:truncated")
        out = data[off[0]:off[0] + n]
        off[0] += n
        return out

    def u64():
        return int.from_bytes(take(8), "big")

    def u32():
        return int.from_bytes(take(4), "big")

    def fr():
        v = int.from_bytes(take(32), "big")
        if v >= R:
            raise Refused("Key:scalar not canonical")
        return v

    def g1():
        try:
            return decode_g1(take(32), True)
        except Refused as e:
            raise Refused("Key:" + str(e))

    if u64() != 0:
        raise Refused("Key:unversioned")
    if u64() != 1:
        raise Refused("Key:version")
    k = Key()
    k.size = u64()
    k.size_inv = fr()
    k.omega = fr()
    nb = u64()
    k.coset = fr()
    k.s = [g1(), g1(), g1()]
    k.ql, k.qr, k.qm, k.qo, k.qk = g1(), g1(), g1(), g1(), g1()
    if u32() != 0:
        raise Refused("Key:Qcp not empty")
    k.g1 = g1()
    k.g2 = [decode_g2(take(64)), decode_g2(take(64))]
    take(LINES_LEN)
    if u32() != 0:
        raise Refused("Key:CommitmentConstraintIndexes not empty")
    if off[0] != len(data):
        raise Refused("Key:trailing bytes")
    if nb != n_inputs:
        raise Refused("Key:NbPublicVariables")
    n = k.size
    if n < 2 * nb or n & (n - 1) or n.bit_length() - 1 > 28:
        raise Refused("Key:Size")
    if k.size_inv * n % R != 1:
        raise Refused("Key:SizeInv")
    if pow(k.omega, n, R) != 1 or pow(k.omega, n // 2, R) != R - 1:
        raise Refused("Key:Generator")
    un = pow(k.coset, n, R)
    if un in (1, R - 1):
        raise Refused("Key:CosetShift")
    if k.g1 != G1_GEN:
        raise Refused("Key:G1")
    if k.g2[0] != G2_GEN:
        raise Refused("Key:G2[0]")
    k.nb = nb
    return k


# ---- the verifier (README "The Fiat-Shamir transcript, byte for byte" and the equations after it) -----------------------------------------------------------
def challenge(name, previous, bindings):
    h = hashlib.sha256()
    h.update(name)
    if previous is not None:
        h.update(previous)
    for b in bindings:
        h.update(b)
    raw = h.digest()
    return raw, int.from_bytes(raw, "big") % R


def s32(v):
    return (v % R).to_bytes(32, "big")


def verify(k, proof_bytes, inputs_bytes):
    try:
        pf = decode_proof(proof_bytes)
        if len(inputs_bytes) != k.nb:
            raise Refused("PublicInputCount")
        w = []
        for b in inputs_bytes:
            if len(b) != 32:
                raise Refused("PublicInputLength")
            v = int.from_bytes(b, "big")
            if v >= R:
                raise Refused("PublicInputNotCanonical")
            w.append(v)
    except Refused as e:
        return "reject:" + str(e)
    lro, z, h = pf["lro"], pf["z"], pf["h"]
    lin_at_zeta, l, r, o, s1, s2 = pf["claimed"]
    zu = pf["zu"]
    # the four challenges
    g_raw, gamma = challenge(b"gamma", None, [g1_raw(p) for p in k.s + [k.ql, k.qr, k.qm, k.qo, k.qk]] + [s32(x) for x in w] + [g1_raw(p) for p in lro])
    b_raw, beta = challenge(b"beta", g_raw, [])
    a_raw, alpha = challenge(b"alpha", b_raw, [g1_raw(z)])
    _, zeta = challenge(b"zeta", a_raw, [g1_raw(p) for p in h])
    n, omega = k.size, k.omega
    zh = (pow(zeta, n, R) - 1) % R
    if (zeta - 1) % R == 0:
        return "reject:DegenerateChallenge"
    l1 = zh * pow((n * (zeta - 1)) % R, R - 2, R) % R  # L1(zeta) = (zeta^n - 1) / (n (zeta - 1))
    pi, wi = 0, 1
    for x in w:
        den = (zeta - wi) % R
        if den == 0:
            return "reject:DegenerateChallenge"
        pi = (pi + x * wi * zh * pow(n * den % R, R - 2, R)) % R  # w_i (omega^i / n) (zeta^n - 1) / (zeta - omega^i)
        wi = wi * omega % R
    a2l1 = alpha * alpha % R * l1 % R
    # the algebraic relation: -(PI - alpha^2 L1 + alpha (l + beta s1 + gamma)(r + beta s2 + gamma)(o + gamma) Z(omega zeta)) equals claimed[0]
    const_lin = -(pi - a2l1 + alpha * (l + beta * s1 + gamma) * (r + beta * s2 + gamma) * (o + gamma) * zu) % R
    if const_lin != lin_at_zeta:
        return "reject:AlgebraicRelation"
    # the linearised digest: l[Ql] + r[Qr] + lr[Qm] + o[Qo] + [Qk] + _s1[S3] + (alpha^2 L1 + _s2)[Z] - Z_H(zeta)([H0] + zeta^(n+2)[H1] + zeta^(2(n+2))[H2])
    u = k.coset
    s1c = alpha * (l + beta * s1 + gamma) * (r + beta * s2 + gamma) * beta * zu % R
    s2c = -alpha * (l + beta * zeta + gamma) * (r + beta * u * zeta + gamma) * (o + beta * u * u * zeta + gamma) % R
    zn2 = pow(zeta, n + 2, R)
    lin = g1_msm([
        (k.ql, l), (k.qr, r), (k.qm, l * r), (k.qo, o), (k.qk, 1), (k.s[2], s1c), (z, a2l1 + s2c),
        (h[0], -zh), (h[1], -zh * zn2), (h[2], -zh * zn2 * zn2),
    ])
    # the fold (a second transcript, "gamma": zeta, the six digests, the six claimed values, Z(omega zeta))
    digests = [lin, lro[0], lro[1], lro[2], k.s[0], k.s[1]]
    values = [lin_at_zeta, l, r, o, s1, s2]
    f_raw, fg = challenge(b"gamma", None, [s32(zeta)] + [g1_raw(d) for d in digests] + [s32(v) for v in values] + [s32(zu)])
    powers = [pow(fg, i, R) for i in range(6)]
    folded = g1_msm(list(zip(digests, powers)))
    v = sum(a * b for a, b in zip(values, powers)) % R
    # lambda = SHA-256("AGC-PLONK-BATCH-V1" || fold challenge || zeta || H_batched || H_shifted || Z) mod r
    lam = int.from_bytes(hashlib.sha256(b"AGC-PLONK-BATCH-V1" + f_raw + s32(zeta) + g1_raw(pf["hb"]) + g1_raw(pf["hs"]) + g1_raw(z)).digest(), "big") % R
    if lam == 0:
        return "reject:DegenerateBatch"
    # e(D + lambda Z - (v + lambda zu) G + zeta H1 + lambda omega zeta H2, G2) * e(-(H1 + lambda H2), [tau]G2) = 1
    left = g1_msm([(folded, 1), (z, lam), (G1_GEN, -(v + lam * zu)), (pf["hb"], zeta), (pf["hs"], lam * omega % R * zeta)])
    right = g1_add(pf["hb"], g1_mul(pf["hs"], lam))
    if pairing_product_is_one([(left, k.g2[0]), (g1_neg(right), k.g2[1])]):
        return "accept"
    return "reject:OpeningCheck"


# ---- the self-check ------------------------------------------------------------------------------------------------------------------------------------------
def self_check():
    checks = []

    def ok(name, cond):
        checks.append((name, bool(cond)))
        print("%-58s %s" % (name, "ok" if cond else "FAILED"), flush=True)

    ok("SHA-256 of the empty message", hashlib.sha256(b"").hexdigest() == "e3b0c44298fc1c149afbf4c8996fb92427ae41e4649b934ca495991b7852b855")
    ok("the G1 generator is on the curve", g1_on_curve(G1_GEN))
    ok("r * G1 is the identity (the G1 generator is in the subgroup)", g1_mul(G1_GEN, R - 1) == g1_neg(G1_GEN) and g1_add(g1_mul(G1_GEN, R - 1), G1_GEN) is None)
    ok("the G2 generator is on the twist", ec_on_curve(G2_GEN, B2))
    ok("r * G2 is the identity (the G2 generator is in the subgroup)", ec_mul(G2_GEN, R) is None)
    ok("the twisted G2 generator is on y^2 = x^3 + 3 over Fq12", ec_on_curve(twist(G2_GEN), B12))
    a = FQ2([123456789, 987654321])
    sq = fq2_sqrt(a * a)
    ok("a square root in Fq2 squares back", sq is not None and sq * sq == a * a)
    x = FQ12([i * i + 7 for i in range(12)])
    ok("an Fq12 inverse multiplies to one", x * x.inv() == FQ12.one())
    e = pairing(G2_GEN, G1_GEN)
    ok("e(P, Q) is not one (non-degenerate)", e != FQ12.one())
    ok("e(P, Q)^r is one", e ** R == FQ12.one())
    e2p = pairing(G2_GEN, g1_add(G1_GEN, G1_GEN))
    e2q = pairing(ec_add(G2_GEN, G2_GEN), G1_GEN)
    ok("e(2P, Q) = e(P, Q)^2", e2p == e * e)
    ok("e(P, 2Q) = e(P, Q)^2", e2q == e * e)
    ok("e(P, Q) e(-P, Q) = 1 (the product check)", pairing_product_is_one([(G1_GEN, G2_GEN), (g1_neg(G1_GEN), G2_GEN)]))
    ok("e(3P, Q) e(-P, 3Q) = 1", pairing_product_is_one([(g1_mul(G1_GEN, 3), G2_GEN), (g1_neg(G1_GEN), ec_mul(G2_GEN, 3))]))
    ok("e(P, Q) e(P, Q) is not 1", not pairing_product_is_one([(G1_GEN, G2_GEN), (G1_GEN, G2_GEN)]))
    bad = [n for n, c in checks if not c]
    print("self-check: %d of %d known answers hold%s" % (len(checks) - len(bad), len(checks), "" if not bad else "; FAILED: " + ", ".join(bad)))
    return 0 if not bad else 1


def serve():
    keys = {}
    for line in sys.stdin:
        f = line.split()
        if not f:
            continue
        try:
            if f[0] == "key" and len(f) == 4:
                with open(f[3], "rb") as fh:
                    data = fh.read()
                try:
                    keys[f[1]] = read_key(data, int(f[2]))
                    reply = "ok"
                except Refused as e:
                    reply = "reject:" + str(e)
            elif f[0] == "verify" and len(f) == 4:
                proof = b"" if f[2] == "-" else bytes.fromhex(f[2])
                inputs = [] if f[3] == "-" else [bytes.fromhex(x) for x in f[3].split(",")]
                reply = verify(keys[f[1]], proof, inputs)
            else:
                print("verify_ref: not a command: %r" % line[:80], file=sys.stderr)
                return 2
        except (KeyError, ValueError, OSError) as e:
            print("verify_ref: %r on %r" % (e, line[:80]), file=sys.stderr)
            return 2
        sys.stdout.write(reply + "\n")
        sys.stdout.flush()
    return 0


if __name__ == "__main__":
    if "--self-check" in sys.argv:
        sys.exit(self_check())
    if "--serve" in sys.argv:
        sys.exit(serve())
    print(__doc__)
    sys.exit(2)
