"""Pins simulate.lwma_next (the vectorised LWMA behind the epoch-drift tables) to lwma.next_target (the
scalar port that reproduces the node's targets on 290 of 290 real blocks). Random windows, including
non-monotone timestamps, solve times over the 6x clip, and the mn/mx clamps. Exits non-zero on any mismatch."""
import sys
import numpy as np
import lwma
import simulate

W, N, T = simulate.W, 2000, simulate.T
rng = np.random.default_rng(20260924)
bad = 0
for kind in ("exp", "wild", "clamp"):
    ts = np.zeros((N, W + 1), dtype=np.int64)
    d = np.zeros((N, W + 1), dtype=np.int64)
    for c in range(N):
        base = int(rng.integers(10, 10**5))
        if kind == "exp":
            gaps = np.floor(rng.exponential(120, W + 1)).astype(np.int64)
        else:                                       # negative gaps and gaps beyond the 6x clip
            gaps = rng.integers(-300, 6 * T * 40, W + 1)
        ts[c] = 10**9 + np.cumsum(gaps)
        d[c] = rng.integers(1, base * 100, W + 1)
    mn, mx = (1, lwma.MAX_DIFFICULTY) if kind != "clamp" else (5000, 60000)
    vec = simulate.lwma_next(ts, d, mn, mx)
    for c in range(N):
        entries = list(zip(ts[c].tolist(), d[c].tolist()))
        if int(vec[c]) != lwma.next_target(entries, T, mn, mx):
            bad += 1
print(f"{3 * N} windows, {bad} mismatches")
sys.exit(1 if bad else 0)
