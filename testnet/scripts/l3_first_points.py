#!/usr/bin/env python3
"""Story 4.8 L3 first data points: helpers + stages (a first measurement, not the full leg). Test tooling, localnet only.
usage: l3_first_points.py setup | fan K OUTDIR | block MINER_NODE N OUTDIR LABEL"""
import json, os, subprocess, sys, time
from pathlib import Path
sys.path.insert(0, str(Path(__file__).resolve().parent))
import agcnet as A
import agc_live as L

ROOT = A.ROOT
BIN = ROOT / "node/target/release/examples"
LOAD = BIN / "agc_load"
WD = A.RUN / os.environ.get("L3_WD", "wallets/story-4-8-l3")
WALLET = WD / "l3.agcw"
TAG = "33" * 32
ENV = dict(os.environ, AGC_PLONK_DIR=os.path.expanduser("~/scratch/plonk755"))
PK = json.loads((WD / "new.json").read_text())["pk"]
STATE = WD / "blocks.json"

def sh(argv, timeout=3000):
    t = time.time()
    r = subprocess.run([str(a) for a in argv], capture_output=True, text=True, timeout=timeout, env=ENV)
    if r.returncode != 0:
        raise A.Fail(f"{argv[1] if len(argv)>1 else argv[0]} failed rc={r.returncode}: {r.stderr.strip()[-1500:]}")
    last = [l for l in r.stdout.splitlines() if l.startswith("{")][-1]
    d = json.loads(last); d["_wall_s"] = round(time.time() - t, 2)
    return d

def grpc(net, i): return f"127.0.0.1:{net.nodes[i]['grpc']}"

def shaper_snap():
    """Per-front byte counters of both hosts' shapers (Story 4.8 T1's JSON files), with each file's own write time."""
    out = {}
    try:
        d = json.loads((A.RUN / "shaper-main.json").read_text()); out["main"] = {"written": d["written"], "fronts": d["fronts"]}
    except Exception as e: out["main"] = {"error": str(e)}
    try:
        r = subprocess.run(["ssh", "server", "cat ./testnet/run/shaper-server.json"], capture_output=True, text=True, timeout=30)
        d = json.loads(r.stdout); out["server"] = {"written": d["written"], "fronts": d["fronts"]}
    except Exception as e: out["server"] = {"error": str(e)}
    out["taken_main_epoch_s"] = time.time()
    return out

def load_state():
    return json.loads(STATE.read_text()) if STATE.exists() else []

def save_state(s): STATE.write_text(json.dumps(s, indent=1))

def tip(net, i):
    return A.tip(net, i)

def stock_check(net, outdir, node):
    return sh([LOAD, "stock", "--index", Path(outdir) / "index.json", "--node", grpc(net, node)])

def submit(net, outdir, rate, nodes):
    argv = [LOAD, "submit", "--index", Path(outdir) / "index.json", "--rate", rate]
    for n in nodes: argv += ["--node", grpc(net, n)]
    return sh(argv)

def pool_count(net, i):
    # best effort: the node's http status (not used for gating)
    return None

def main():
    cmd = sys.argv[1]
    net = A.Net()
    if cmd == "setup":
        rows = L.mine(net, 0, 70, coinbase=(PK, TAG))
        print(json.dumps({"mined": len(rows), "first": rows[0], "last": rows[-1]}))
    elif cmd == "empty":
        rows = L.mine(net, 0, int(sys.argv[2]), coinbase=(PK, TAG))
        print(json.dumps([(r["height"], r["block_bytes"]) for r in rows]))
    elif cmd in ("fan", "block"):
        # fan K OUTDIR [threads]            block N OUTDIR MINER_NODE [threads]
        if cmd == "fan":
            n, out, miner, thr = int(sys.argv[2]), Path(sys.argv[3]), 0, (sys.argv[4] if len(sys.argv) > 4 else "2")
        else:
            n, out, miner, thr = int(sys.argv[2]), Path(sys.argv[3]), int(sys.argv[4]), (sys.argv[5] if len(sys.argv) > 5 else "2")
        out.mkdir(parents=True, exist_ok=True)
        t0 = time.time()
        if cmd == "fan":
            b = sh([LOAD, "fanout", "--wallet", WALLET, "--node", grpc(net, 0), "--out-dir", out, "--notes", n, "--threads", thr])
        else:
            b = sh([LOAD, "build", "--wallet", WALLET, "--node", grpc(net, 0), "--out-dir", out, "--payments", n, "--threads", thr])
        print("build", json.dumps(b)[:900], flush=True)
        st = stock_check(net, out, miner)
        print("stock", json.dumps(st)[:500], flush=True)
        if not st.get("fresh"): raise A.Fail("stock stale after build: " + json.dumps(st))
        nodes = [0, 1, 5, 6] if miner == 0 else [7, 8, 0, 5]
        snap0 = shaper_snap()
        t_sub = time.time()
        s = submit(net, out, "3.86", nodes)
        t_sub_end = time.time()
        print("submit", json.dumps(s)[:1500], flush=True)
        idx = json.loads((out / "index.json").read_text())
        files = [Path(p["file"]) if Path(p["file"]).is_absolute() else (Path.cwd() / p["file"]) for p in idx["payments"]]
        # wait until the MINER's node reports every payment pending (in its pool)
        t_wait = time.time(); missing = len(files)
        while time.time() - t_wait < 120:
            missing = 0
            for f in files:
                r = subprocess.run([str(BIN / "agc_pay"), "status", "--payment", str(f), "--node", grpc(net, miner)], capture_output=True, text=True)
                if json.loads(r.stdout.splitlines()[-1])["state"] != "pending": missing += 1
            print(f"  pool wait: {len(files) - missing}/{len(files)} pending at node {miner}", flush=True)
            if missing == 0: break
            time.sleep(3)
        pool_wait_s = round(time.time() - t_wait, 1)
        tip_before = tip(net, miner)
        t_mine = time.time()
        rows = L.mine(net, miner, 1, coinbase=(PK, TAG))
        t_mined = time.time()
        print("mined", json.dumps(rows), flush=True)
        time.sleep(25)
        snap1 = shaper_snap()
        stt = load_state(); stt.append({"kind": cmd, "miner": miner, "requested": n, "build": b, "submit": s, "pool_missing_at_mine": missing, "pool_wait_s": pool_wait_s,
            "miner_call_start_epoch_s": t_mine, "miner_call_end_epoch_s": t_mined, "submit_start": t_sub, "submit_end": t_sub_end, "mined": rows, "shaper_before_submit": snap0, "shaper_after_block_25s": snap1}); save_state(stt)
    elif cmd == "tip":
        print(json.dumps({i: tip(net, i) for i in range(net.n)}, default=str)[:600])
    else:
        raise SystemExit("unknown")

if __name__ == "__main__":
    main()
