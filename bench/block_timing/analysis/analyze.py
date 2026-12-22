import csv, re, datetime as dt, json, sys
import numpy as np
from scipy import stats
import lwma

import os
# the committed data under bench/block_timing/analysis/; AGC_TIMING_DIR points at another run's dumps (not $SCRATCH, which the README exports)
S = os.environ.get("AGC_TIMING_DIR", os.path.dirname(os.path.abspath(__file__)) + "/..")
T = 120
WARM = 46   # the LWMA window (45 solve times) is full from block 46: exclude earlier blocks from the "steady" figures

def load_tari(case):
    rows = []
    for r in csv.DictReader(open(f"{S}/analysis/{case}_headers.csv")):
        ts = int(dt.datetime.strptime(r["Timestamp"], "%Y-%m-%d %H:%M:%S UTC").replace(tzinfo=dt.timezone.utc).timestamp())
        rows.append((int(r["Height"]), ts, int(r["TargetDifficulty"]), int(r["Achieved"])))
    return rows

def load_monero(case):
    out = {}
    for line in open(f"{S}/analysis/{case}_monerod_heights.log", errors="ignore"):
        m = re.search(r"(\d{4}-\d\d-\d\d \d\d:\d\d:\d\d\.\d+)\s+I .*HEIGHT (\d+), difficulty:\s+(\d+)", line)
        if m:
            t = dt.datetime.strptime(m.group(1), "%Y-%m-%d %H:%M:%S.%f").replace(tzinfo=dt.timezone.utc).timestamp()
            out[int(m.group(2))] = t
    return [out[h] for h in sorted(out) if h >= 1]

def dist(x, label):
    x = np.asarray(x, float)
    p = lambda q: np.percentile(x, q)
    print(f"  {label}: n={len(x)} mean={x.mean():.1f} sd={x.std(ddof=1):.1f} var={x.var(ddof=1):.0f} min={x.min():.0f} "
          f"p50={p(50):.0f} p90={p(90):.0f} p95={p(95):.0f} p99={p(99):.0f} max={x.max():.0f}")
    return x

def boot_mean(x, n=20000, seed=1):
    rng = np.random.default_rng(seed)
    m = rng.choice(x, (n, len(x))).mean(axis=1)
    return np.percentile(m, [2.5, 97.5])

res = {}
node_mismatches = 0   # the node-reproduction claim (D-21 item 2) must fail loudly, not just print
for case in "AB":
    print(f"===== Case {case} =====")
    tr = load_tari(case)
    mo = load_monero(case)
    ts = np.array([r[1] for r in tr])
    h = np.array([r[0] for r in tr])
    iv_all = np.diff(ts)                       # intervals between block h and h+1, for h = 1..n-1
    iv_ss = iv_all[h[1:] >= WARM]              # blocks 46.. (window full)
    print(f"Tari blocks: {len(tr)}; span {(ts[-1]-ts[0])/3600:.2f} h from block 1 to block {h[-1]}")
    a = dist(iv_all, "Tari intervals, all (blocks 2..N)")
    b = dist(iv_ss, f"Tari intervals, steady (blocks >= {WARM})")
    lo, hi = boot_mean(b)
    print(f"  steady mean 95% bootstrap CI: [{lo:.1f}, {hi:.1f}] s;  exponential(mean={b.mean():.0f}) would give p50={0.693*b.mean():.0f} p95={2.996*b.mean():.0f}")
    print(f"  -> epoch length at the steady mean: {21600*b.mean()/3600:.1f} h (CI {21600*lo/3600:.1f}..{21600*hi/3600:.1f}); ideal 720 h; drift {21600*(b.mean()-T)/3600:+.1f} h")
    mi = np.diff(np.array(mo))
    print(f"Monero blocks: {len(mo)}  (heights 1..{len(mo)})")
    dist(mi, "Monero intervals")
    # coincidence of Tari blocks with Monero blocks (within 2.5 s: whole-second header stamps plus template age)
    mos = np.array(mo)
    coin = 0
    for t in ts[1:]:
        if np.min(np.abs(mos - t)) <= 2.5:
            coin += 1
    print(f"  Tari blocks with a Monero block within 2.5 s: {coin}/{len(ts)-1} ({100*coin/(len(ts)-1):.0f}%)")
    tari_share_of_monero = coin / len(mos)
    print(f"  Monero blocks that are also Tari blocks: about {coin}/{len(mos)} ({100*coin/len(mos):.1f}%)")
    # independence: for each Tari interval, the length of the Monero interval that contains the closing block's predecessor..
    # correlation of successive-interval sizes (Tari vs Monero gap sampled at the Tari block time)
    res[case] = dict(iv_ss=b, iv_all=a, mi=mi, ts=ts, h=h, tr=tr)
    # LWMA recomputation from AGC timestamps only
    entries = []   # the node excludes the genesis block from the window (verified: block 3 target 30000 = 1000*T*32/(4 s*32*1))
    ok = 0; mism = []
    for (hh, t, tgt, ach) in tr:
        win = entries[-(lwma.WINDOW + 1):]
        calc = lwma.next_target(win, T, 1000, lwma.MAX_DIFFICULTY)
        if calc == tgt: ok += 1
        else: mism.append((hh, calc, tgt))
        entries.append((t, tgt))
    node_mismatches += len(mism)
    print(f"  LWMA recomputed from AGC header timestamps + AGC difficulties only: {ok}/{len(tr)} blocks match the node's TargetDifficulty exactly; mismatches: {mism[:5]}")
    # counterfactual: does the node difficulty correlate with Monero-side quantities?
    tg = np.array([r[2] for r in tr], float)
    ratio = tg[h >= WARM]
    print(f"  target difficulty (steady): mean={ratio.mean():.0f} sd={ratio.std():.0f} (cv {ratio.std()/ratio.mean():.2f})")

print("===== Case A vs Case B =====")
a, b = res["A"]["iv_ss"], res["B"]["iv_ss"]
ks = stats.ks_2samp(a, b); mw = stats.mannwhitneyu(a, b)
print(f"  Tari steady intervals A vs B: KS D={ks.statistic:.3f} p={ks.pvalue:.3f};  Mann-Whitney p={mw.pvalue:.3f};  mean A={a.mean():.1f} B={b.mean():.1f}")
print(f"  Monero mean interval: A={np.mean(res['A']['mi']):.1f} s, B={np.mean(res['B']['mi']):.1f} s  (ratio {np.mean(res['B']['mi'])/np.mean(res['A']['mi']):.0f}x)")
# pooled steady
pool = np.concatenate([a, b])
print("  pooled:")
dist(pool, "Tari steady intervals A+B")
lo, hi = boot_mean(pool)
print(f"  pooled mean CI [{lo:.1f}, {hi:.1f}] s")
# exponential goodness-of-fit
for c in "AB":
    x = res[c]["iv_ss"]
    print(f"  case {c}: KS vs Exponential(mean {x.mean():.0f}): p={stats.kstest(x, 'expon', args=(0, x.mean())).pvalue:.3f}")
# autocorrelation
for c in "AB":
    x = res[c]["iv_ss"]
    print(f"  case {c}: lag-1 autocorrelation {np.corrcoef(x[:-1], x[1:])[0,1]:+.3f}")
if node_mismatches:
    sys.exit(f"LWMA reproduction FAILED: {node_mismatches} block(s) differ from the node's TargetDifficulty")
