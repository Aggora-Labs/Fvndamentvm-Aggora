import numpy as np, math
from simulate import run, summarize, EPOCH, T
H = 1e7
HOUR = 3600.0
MONTH = 720 * HOUR

def growth(x):   # hashrate multiplies by x every 720 h, continuously
    g = math.log(x) / MONTH
    return lambda t: H * np.exp(g * t)

def step(x, at):  # hashrate jumps by x at `at` seconds
    return lambda t: np.where(t < at, H, H * x)

def ou(vol_per_sqrt_hour, seed):
    """Not used: hashrate random walks are path-dependent per chain; see main."""

if __name__ == "__main__":
    C = 200
    for label, fn in [
        ("hashrate x2 per epoch (steady growth)", growth(2)),
        ("hashrate x10 per epoch (launch ramp)", growth(10)),
        ("hashrate /2 per epoch (decay)", growth(0.5)),
    ]:
        ts = run(C, EPOCH, fn, seed=2)
        summarize(ts, label)
    # abrupt step during epoch at simulated hour 300, counted from the warm-up start (~288 h into the epoch); the difficulty lags ~1 window
    for label, fn in [("hashrate steps x2 at hour 300", step(2, 300*HOUR)), ("hashrate steps x0.5 at hour 300", step(0.5, 300*HOUR)), ("hashrate steps x10 at hour 300", step(10, 300*HOUR)), ("hashrate steps x0.1 at hour 300", step(0.1, 300*HOUR))]:
        ts = run(C, EPOCH, fn, seed=3)
        summarize(ts, label)
