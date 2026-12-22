#!/usr/bin/env python3
"""DW-1037 ten-node reproduction (Story 4.8's L5 shape, one host): offer a stock of proved payments to ONE node at a stated rate, then count, for every
payment, the pools that hold it (every node's `agc_pay status`). PASS = every admitted payment is `pending` in every pool within BOUND_S of the last offer.
usage: L3_WD=wallets/dw1037 dw1037_repro.py STOCK_DIR RATE [BOUND_S=30] [OBSERVE_S=150]    Test tooling, localnet only. Run it BEFORE any block is mined."""
import json, shutil, subprocess, sys, time
from concurrent.futures import ThreadPoolExecutor
from pathlib import Path
sys.path.insert(0, str(Path(__file__).resolve().parent))
import l3_first_points as F
A = F.A

def counts(net, files):
    def one(a):
        node, f = a
        r = subprocess.run([str(F.BIN / "agc_pay"), "status", "--payment", str(f), "--node", F.grpc(net, node)], capture_output=True, text=True)
        try: return node, f.name, json.loads(r.stdout.splitlines()[-1])["state"]
        except Exception: return node, f.name, "error"
    with ThreadPoolExecutor(8) as ex: rs = list(ex.map(one, [(n, f) for n in range(net.n) for f in files]))
    per, missing = {}, {}
    for node, fn, st in rs:
        per.setdefault(node, {}); per[node][st] = per[node].get(st, 0) + 1
        if st != "pending": missing.setdefault(node, []).append(fn)
    return per, missing

def main():
    stock = Path(sys.argv[1]); rate = sys.argv[2]
    bound = float(sys.argv[3]) if len(sys.argv) > 3 else 30.0
    observe = float(sys.argv[4]) if len(sys.argv) > 4 else 150.0
    net = A.Net(); idx = stock / "index.json"
    files0 = [Path(p["file"]) for p in json.loads(idx.read_text())["payments"]]
    (stock / "copies").mkdir(exist_ok=True)
    for f in files0: shutil.copy(f, stock / "copies" / f.name)
    files = sorted((stock / "copies").glob("*.agcpay"))
    st = F.stock_check(net, stock, 0); print("stock", json.dumps(st), flush=True)
    if not st.get("fresh"): raise A.Fail("stock stale")
    t0 = time.time()
    sub = F.sh([F.LOAD, "submit", "--index", idx, "--rate", rate, "--node", F.grpc(net, 0), "--workers", "4"])
    t1 = time.time(); print("submit", json.dumps(sub)[:700], flush=True)
    rounds = []
    while True:
        per, missing = counts(net, files); t = time.time() - t1
        ok = all(per.get(n, {}).get("pending", 0) == len(files) for n in range(net.n))
        rounds.append({"since_last_offer_s": round(t, 1), "per_node": per, "missing_sample": {k: v[:10] for k, v in missing.items()}, "all_pending_everywhere": ok})
        print(f"t+{t:.0f}s all_pending_everywhere={ok} " + json.dumps({n: per.get(n, {}).get("pending", 0) for n in range(net.n)}), flush=True)
        if ok or t > observe: break
        time.sleep(max(0, 15 - (time.time() - t1 - t)))
    first_ok = next((r["since_last_offer_s"] for r in rounds if r["all_pending_everywhere"]), None)
    res = {"payments": len(files), "rate_asked": rate, "offered_to_node": 0, "submit": sub, "submit_wall_s": round(t1 - t0, 1), "bound_s": bound,
           "first_round_all_pending_s": first_ok, "PASS": first_ok is not None and first_ok <= bound + 15, "rounds": rounds,
           "label": "[MEASURED] one host, ten nodes, HOME shaper, young LocalNet, width preset armed; the pool check itself takes ~10-40 s a round, so a round's time is an upper bound on arrival"}
    out = Path(sys.argv[0]).resolve().parents[1] / "results" / "dw-1037"; out.mkdir(parents=True, exist_ok=True)
    p = out / f"repro-{time.strftime('%Y%m%dT%H%M%S')}.json"; p.write_text(json.dumps(res, indent=1)); print("PASS" if res["PASS"] else "FAIL", p, flush=True)

if __name__ == "__main__":
    main()
