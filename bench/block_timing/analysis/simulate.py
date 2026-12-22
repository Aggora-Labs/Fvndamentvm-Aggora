"""Monte Carlo of Tari's LWMA (port in lwma.py, vectorised over independent chains) at AGC's 120 s target
and 45-block window, mining with a given hash-rate path. Inputs are only AGC's own header timestamps: the
process has no Monero term. Solve time ~ Exponential(difficulty / hashrate); header timestamps are whole
seconds (the node stamps the template with the wall clock)."""
import numpy as np, sys, os
import lwma

# Story 1.25 (D-805): defaults are AGC's 60 s target, 90-block window and 43,200-block epoch; AGC_T=120 AGC_W=45 AGC_EPOCH=21600
# reproduce spike-block-timing.md's 120 s record (D-21).
T = int(os.environ.get('AGC_T', 60))
W = lwma.WINDOW           # entries kept = W + 1
M, RATIO = 32, 6
EPOCH = int(os.environ.get('AGC_EPOCH', 43200))


def lwma_next(ts, d, mn, mx):
    """ts, d: int64 arrays (C, W+1) oldest first. Vectorised raw_difficulty + clamp."""
    C, L = ts.shape
    n = L - 1
    idx = np.arange(L, dtype=np.int64)
    this = idx + np.maximum.accumulate(ts - idx, axis=1)      # this_i = max(ts_i, this_{i-1}+1)
    solve = this[:, 1:] - this[:, :-1]
    max_scaled = T * RATIO * M
    scaled = np.minimum(np.minimum(solve, max_scaled * M) * M, max_scaled)
    weights = np.arange(1, n + 1, dtype=np.int64)
    weighted = (scaled * weights).sum(axis=1)
    ave = d[:, 1:].sum(axis=1) // n
    k = n * (n + 1) * T * M // 2
    raw = ave * k // weighted
    return np.clip(raw, mn, mx)


def run(chains, blocks, hashrate_fn, seed, d0=None, warm=300):
    """hashrate_fn(t_seconds_array) -> hashes/s array. Returns the (C, blocks) int64 array of whole-second header timestamps."""
    rng = np.random.default_rng(seed)
    h0 = float(hashrate_fn(np.zeros(chains))[0])
    D0 = int(h0 * T) if d0 is None else d0
    mn, mx = 1, lwma.MAX_DIFFICULTY
    # warm start: a full window mined at constant difficulty D0 and hashrate h0
    ts = np.zeros((chains, W + 1), dtype=np.int64)
    d = np.full((chains, W + 1), D0, dtype=np.int64)
    t = np.zeros(chains)
    for i in range(W + 1):
        t = t + rng.exponential(D0 / h0, chains)
        ts[:, i] = np.floor(t).astype(np.int64)
    tsout = np.empty((chains, blocks), dtype=np.int64)
    for b in range(-warm, blocks):
        nd = lwma_next(ts, d, mn, mx)
        h = hashrate_fn(t)
        t = t + rng.exponential(nd / h)
        stamp = np.floor(t).astype(np.int64)
        ts = np.concatenate([ts[:, 1:], stamp[:, None]], axis=1)
        d = np.concatenate([d[:, 1:], nd[:, None]], axis=1)
        if b >= 0:
            tsout[:, b] = stamp
    return tsout


def summarize(tsout, label):
    iv = np.diff(tsout, axis=1).astype(float)
    flat = iv.ravel()
    ep = tsout[:, EPOCH - 1] - tsout[:, 0] if tsout.shape[1] >= EPOCH else None
    print(f"[{label}] n={flat.size} mean={flat.mean():.3f} sd={flat.std():.3f} p50={np.percentile(flat,50):.1f} "
          f"p95={np.percentile(flat,95):.1f} p99={np.percentile(flat,99):.1f} max={flat.max():.0f} var={flat.var():.1f}")
    ac = [np.corrcoef(iv[:, :-l].ravel(), iv[:, l:].ravel())[0, 1] for l in (1, 2, 3)]
    print(f"    lag-1..3 autocorrelation of intervals: {ac[0]:+.4f} {ac[1]:+.4f} {ac[2]:+.4f}")
    if ep is not None:
        # epoch = EPOCH blocks -> EPOCH - 1 intervals between its first and last block; add one mean interval
        e = (ep + flat.mean()) / 3600.0
        print(f"    epoch length over {len(e)} chains: mean={e.mean():.3f} h (ideal 720 h either way: an epoch is a month of blocks at the target) sd={e.std():.3f} h "
              f"p2.5={np.percentile(e,2.5):.2f} p97.5={np.percentile(e,97.5):.2f} min={e.min():.2f} max={e.max():.2f}")
    return iv


if __name__ == "__main__":
    chains = int(sys.argv[1]) if len(sys.argv) > 1 else 200   # spike §5 reports 200 chains
    H = 1e7
    ts = run(chains, EPOCH, lambda t: np.full_like(t, H), seed=1)
    summarize(ts, "constant hashrate")
