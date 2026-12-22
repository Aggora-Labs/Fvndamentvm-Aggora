"""archive/experiments/money-flow/RULES.md in Python, shared by the Noir and Aleo harnesses.

The Rust simulator (sim/) implements the same rules; with the same N, E and SEED all three
must produce identical per-city counters. Nothing here is proof-related: this is the plan
(who pays whom, how much) and the reference ledger it must reproduce.
"""
from collections import deque

M64 = (1 << 64) - 1
CITIES = 15_000                 # uniform assignment in the original rules (RULES.md)
ROSTER_SIZE = 28_414            # the frozen LIVE roster (D-808): valid city indices (node-side) are 0 … 28,413
CITY_ID_BOUND = 65_536          # the payment circuit's bound (D-211): headroom above the roster, not membership
A0 = 1_000_000_000_000          # 1,000 AGC at 9 decimals
SEED = 20_260_918
SCALE = 1 << 64


def mix64(x):
    z = (x + 0x9E3779B97F4A7C15) & M64
    z = ((z ^ (z >> 30)) * 0xBF58476D1CE4E5B9) & M64
    z = ((z ^ (z >> 27)) * 0x94D049BB133111EB) & M64
    return z ^ (z >> 31)


def rnd(tag, x):
    return mix64(mix64(SEED ^ tag) ^ (x & M64))


def city(w):
    return rnd(1, w) % CITIES


def k_table(n_max):
    """k(n): 995/1000 applied n times to 2^64, flooring at every step."""
    t, k = [SCALE], SCALE
    for _ in range(n_max):
        k = k * 995 // 1000
        t.append(k)
    return t


def owed(amount, k):
    """The MINIMUM integer with owed * 2^64 >= amount * (2^64 - k)."""
    return -(-(amount * (SCALE - k)) // SCALE)


def plan_spend(w, e, amount, stamp, n, K):
    """Everything RULES.md fixes about wallet w's spend in epoch e (single shard)."""
    age = e - stamp
    k = K[age]
    o = owed(amount, k)
    sp = amount - o
    r = rnd(2, (e << 40) | w)
    v = sp * (10 + (r % 81)) // 100
    to = rnd(3, r) % n
    if to == w:
        to = (w + 1) % n
    return dict(age=age, k=k, owed=o, v=v, change=sp - v, to=to, city=city(w))


def digest(city_in):
    d = 0
    for c, val in enumerate(city_in):
        d = mix64(d ^ mix64(c) ^ (val & M64))
    return d


def reference_ledger(n, epochs):
    """The rules with no chain at all: per-city counters and the final notes total."""
    K = k_table(epochs + 1)
    q = [deque([(A0, 0)]) for _ in range(n)]
    city_in = [0] * CITIES
    for e in range(1, epochs + 1):
        for w in range(n):
            if not q[w] or q[w][0][1] >= e:
                continue
            a, st = q[w].popleft()
            p = plan_spend(w, e, a, st, n, K)
            city_in[p["city"]] += p["owed"]
            q[p["to"]].append((p["v"], e))
            q[w].append((p["change"], e))
    notes = sum(a for qq in q for a, _ in qq)
    return city_in, notes
