"""Cold start from genesis: the window starts empty (the node keeps genesis out of it), difficulty starts at the configured minimum
D0 = F * (H * 120), and the real hashrate is H. Epoch 1 = the first 21,600 blocks. Scalar port (lwma.py)."""
import numpy as np, sys, os
import lwma
T = int(os.environ.get('AGC_T', 60))          # Story 1.25: 60 s; AGC_T=120 AGC_EPOCH=21600 AGC_W=45 reproduce D-21
H = 1e7
EPOCH = int(os.environ.get('AGC_EPOCH', 43200))

def cold(F, seed, blocks=EPOCH):
    rng = np.random.default_rng(seed)
    mn = max(1, int(F * H * T))
    mx = lwma.MAX_DIFFICULTY
    entries = []                            # the node keeps the genesis block out of the window (checked against 290 recorded blocks)
    t = 0.0
    conv = None
    ts_all = []
    for b in range(1, blocks + 1):
        window = entries[-(lwma.WINDOW + 1):]
        d = lwma.next_target(window, T, mn, mx)
        t += rng.exponential(d / H)
        stamp = int(t)
        entries.append((stamp, d))
        ts_all.append(stamp)
        if conv is None and 0.7 * H * T <= d <= 1.4 * H * T and b > 5:
            conv = (b, t / 3600)
    return np.array(ts_all), conv

if __name__ == "__main__":
    n = int(sys.argv[1]) if len(sys.argv) > 1 else 12
    print("F = initial min difficulty / (true hashrate x T).   epoch 1 wall time in hours (ideal 720)")
    for F in [0.001, 0.01, 0.1, 1.0, 10.0, 100.0]:
        eps, convs = [], []
        for s in range(n):
            ts, conv = cold(F, 100 + s)
            eps.append(ts[-1] / 3600)
            convs.append(conv)
        e = np.array(eps)
        cb = [c[0] for c in convs if c]; ch = [c[1] for c in convs if c]
        print(f"F={F:>7}: epoch-1 hours mean={e.mean():8.2f} min={e.min():8.2f} max={e.max():8.2f}; "
              f"first block with target inside 0.7-1.4x of true: block {np.median(cb) if cb else None}, hour {np.median(ch) if ch else None}")
