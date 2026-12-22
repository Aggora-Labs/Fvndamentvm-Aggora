#!/usr/bin/env python3
"""Story 4.8 L5/L7 prep: mine COINBASES blocks to the L5 wallet, then build one stock of PAYMENTS proved payments (split later). Test tooling, localnet only.
usage: L3_WD=wallets/story-4-8-l5 l5_prep.py COINBASES PAYMENTS THREADS"""
import json, sys, time
from pathlib import Path
sys.path.insert(0, str(Path(__file__).resolve().parent))
import l3_first_points as F
A, L = F.A, F.L
cb, n, thr = int(sys.argv[1]), int(sys.argv[2]), sys.argv[3]
net = A.Net(); t0 = time.time(); done = 0
while done < cb:
    k = min(100, cb - done); L.mine(net, 0, k, coinbase=(F.PK, F.TAG)); done += k
print("coinbases", cb, round(time.time() - t0, 1), flush=True)
L.mine(net, 0, 2, coinbase=(F.PK, F.TAG))
out = F.WD / "stock-all"; out.mkdir(parents=True, exist_ok=True)
b = F.sh([F.LOAD, "build", "--wallet", F.WALLET, "--node", F.grpc(net, 0), "--out-dir", out, "--payments", n, "--threads", thr, "--amount", "10000000"], timeout=6000)
print("build", json.dumps(b), flush=True)
print("stock", json.dumps(F.stock_check(net, out, 0)), flush=True)
print("PREP DONE", flush=True)
