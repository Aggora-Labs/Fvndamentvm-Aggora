#!/usr/bin/env python3
"""Story 4.8 L3, 232-payment blocks (prefilled chain; transport and verify only; the width rule was not exercised). One process, one Net().
usage: L3_WD=wallets/story-4-8-l3-232 l3_232.py COINBASES FANOUT_NOTES BLOCKS PAYMENTS   Test tooling, localnet only."""
import json, subprocess, sys, time
from pathlib import Path
sys.path.insert(0, str(Path(__file__).resolve().parent))
import l3_first_points as F
A, L = F.A, F.L

def confirm_all(net, out, node, depth=1):
    idx = json.loads((out / "index.json").read_text())
    bad = 0
    for p in idx["payments"]:
        f = Path(p["file"]) if Path(p["file"]).is_absolute() else Path.cwd() / p["file"]
        r = subprocess.run([str(F.BIN / "agc_pay"), "confirm", "--require-included", "--wallet", str(F.WALLET), "--payment", str(f), "--node", F.grpc(net, node), "--depth", str(depth)],
                           capture_output=True, text=True, env=F.ENV)
        if r.returncode != 0:
            bad += 1
            if bad <= 3: print("confirm FAIL", r.stderr.strip()[-300:], flush=True)
        time.sleep(0.02)
    return bad

def pooled(net, files, node):
    miss = []
    for f in files:
        r = subprocess.run([str(F.BIN / "agc_pay"), "status", "--payment", str(f), "--node", F.grpc(net, node)], capture_output=True, text=True)
        if json.loads(r.stdout.splitlines()[-1])["state"] != "pending": miss.append(f)
    return miss

def run_block(net, kind, n, out, miner, thr="2"):
    out.mkdir(parents=True, exist_ok=True)
    if kind == "fan":
        b = F.sh([F.LOAD, "fanout", "--wallet", F.WALLET, "--node", F.grpc(net, 0), "--out-dir", out, "--notes", n, "--threads", thr], timeout=6000)
    else:
        b = F.sh([F.LOAD, "build", "--wallet", F.WALLET, "--node", F.grpc(net, 0), "--out-dir", out, "--payments", n, "--threads", thr, "--amount", "10000000"], timeout=6000)
    print("build", json.dumps(b)[:700], flush=True)
    st = F.stock_check(net, out, miner); print("stock", json.dumps(st)[:300], flush=True)
    if not st.get("fresh"): raise A.Fail("stock stale: " + json.dumps(st))
    nodes = [0, 1, 5, 6] if miner == 0 else [7, 8, 0, 5]
    snap0 = F.shaper_snap(); t_sub = time.time()
    s = F.submit(net, out, "3.86", nodes); t_sub_end = time.time()
    print("submit", json.dumps(s)[:900], flush=True)
    idx = json.loads((out / "index.json").read_text())
    files = [Path(p["file"]) if Path(p["file"]).is_absolute() else Path.cwd() / p["file"] for p in idx["payments"]]
    t_w = time.time(); miss = files
    while time.time() - t_w < 150:
        miss = pooled(net, miss, miner)
        print(f"  pool wait: {len(files)-len(miss)}/{len(files)} at node {miner}", flush=True)
        if not miss: break
        time.sleep(2)
    pool_wait = round(time.time() - t_w, 1)
    t_mine = time.time(); rows = L.mine(net, miner, 1, coinbase=(F.PK, F.TAG)); t_mined = time.time()
    print("mined", json.dumps(rows), flush=True)
    time.sleep(40)
    snap1 = F.shaper_snap()
    stt = F.load_state(); stt.append({"kind": kind, "miner": miner, "requested": n, "build": b, "submit": s, "pool_missing_at_mine": len(miss), "pool_wait_s": pool_wait,
        "miner_call_start_epoch_s": t_mine, "miner_call_end_epoch_s": t_mined, "submit_start": t_sub, "submit_end": t_sub_end, "mined": rows,
        "shaper_before_submit": snap0, "shaper_after_block_25s": snap1}); F.save_state(stt)
    # one more block (empty, node 0) so confirm --depth 1 sees the payments, then record the spends in the wallet
    L.mine(net, 0, 1, coinbase=(F.PK, F.TAG)); time.sleep(3)
    bad = confirm_all(net, out, 0); print("confirm failures:", bad, flush=True)

def main():
    cb, fan, nblk, npay = map(int, sys.argv[1:5])
    net = A.Net()
    t0 = time.time()
    if cb:
        done = 0
        while done < cb:
            k = min(100, cb - done); L.mine(net, 0, k, coinbase=(F.PK, F.TAG)); done += k
        print("coinbases mined", cb, round(time.time() - t0, 1), flush=True)
    if fan:
        run_block(net, "fan", fan, F.WD / "stock-fan", 0)
        L.mine(net, 0, 2, coinbase=(F.PK, F.TAG))
    for i in range(nblk):
        miner = 7 if i == 1 else 0
        run_block(net, "block", npay, F.WD / f"stock-p{i}", miner)
        print("BLOCK DONE", i, round(time.time() - t0), flush=True)
    print("ALL DONE", flush=True)

if __name__ == "__main__":
    main()
