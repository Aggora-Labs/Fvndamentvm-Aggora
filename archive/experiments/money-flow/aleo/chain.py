#!/usr/bin/env python3
"""The AGC test chain on Aleo: real accounts, real private records, a real local chain.

usage: chain.py <wallets, multiple of 8> <epochs> [--negative]

Starts a fresh `leo devnode`, deploys agc_testnet.aleo, creates one Aleo account per wallet
(deterministic seeds), funds each with credits for fees, mints every wallet a 1,000 AGC Note
record, then runs archive/experiments/money-flow/RULES.md's payment plan. Each payment is `leo execute pay`, signed
and proved by the paying wallet's own key. The chain's finalize checks k and credits the city.
At the end the on-chain city_in mapping is read back and compared with the reference rules.
"""
import json, os, re, subprocess, sys, time, urllib.request
from collections import deque
sys.path.insert(0, os.path.join(os.path.dirname(__file__), ".."))
import rules
from rules import A0, rnd, city, k_table, plan_spend

HERE = os.path.dirname(os.path.abspath(__file__))
PROG = os.path.join(HERE, "agc_testnet")
DEV_KEY = "APrivateKey1zkp8CZNn3yeCseEtxuVPbDCwSyhGW6yZKUYKfgXmcpoGPWH"  # public devnet key
API = "http://localhost:3030/testnet"
ANSI = re.compile(r"\x1b\[[0-9;]*m")


def sh(cmd, cwd=PROG):
    r = subprocess.run(cmd, cwd=cwd, capture_output=True, text=True)
    return r.returncode, ANSI.sub("", r.stdout + r.stderr)


def get(path):
    with urllib.request.urlopen(API + path, timeout=30) as f:
        return json.loads(f.read())


def execute(fn, args, key):
    """leo execute + broadcast. Returns (accepted, tx_id, log)."""
    code, out = sh(["leo", "execute", fn, *args, "--private-key", key, "--endpoint", "http://localhost:3030",
                    "--network", "testnet", "--devnet", "--broadcast", "-y", "--max-wait", "20"])
    m = re.search(r"transaction ID: '(at1[a-z0-9]+)'", out)
    ok = "Transaction accepted" in out and "Transaction rejected" not in out
    return ok, (m.group(1) if m else None), out


def records(tx_id):
    tx = get(f"/transaction/{tx_id}")
    outs = tx["execution"]["transitions"][0]["outputs"]
    return [o["value"] for o in outs if o["type"] == "record"]


def decrypt(ct, key):
    _, out = sh(["leo", "account", "decrypt", "-c", ct, "-k", key], cwd=HERE)
    body = out[out.index("{"): out.rindex("}") + 1]
    return " ".join(body.split())


def account(seed):
    _, out = sh(["leo", "account", "new", "--seed", str(seed)], cwd=HERE)
    pk = re.search(r"(APrivateKey1\w+)", out).group(1)
    addr = re.search(r"(aleo1\w+)", out).group(1)
    return pk, addr


def mapping(name, key):
    try:
        v = get(f"/program/agc_testnet.aleo/mapping/{name}/{key}")
    except Exception:
        return None
    return None if v is None else int(str(v).split("u")[0])


def main():
    n, E = int(sys.argv[1]), int(sys.argv[2])
    negative = "--negative" in sys.argv
    assert n % 8 == 0
    K = k_table(E + 2)
    t0 = time.time()
    log = lambda s: print(f"[{time.time()-t0:7.1f}s] {s}", flush=True)

    # ── a fresh local chain ──
    store = os.path.join(HERE, "devnode-store")
    dn = subprocess.Popen(["leo", "devnode", "start", "--private-key", DEV_KEY, "-s", store, "-c"],
                          cwd=HERE, stdout=subprocess.DEVNULL, stderr=subprocess.DEVNULL)
    # a fresh devnode steps through consensus versions over its first ~20 blocks; the program
    # needs the recent ones, so wait for height 30 before deploying
    for _ in range(120):
        try:
            if int(get("/block/height/latest")) >= 30: break
        except Exception:
            pass
        time.sleep(2)
    try:
        code, out = sh(["leo", "deploy", "--private-key", DEV_KEY, "--endpoint", "http://localhost:3030",
                        "--network", "testnet", "--devnet", "--broadcast", "-y"])
        assert "Deployment confirmed" in out, out[-2000:]
        log("deployed agc_testnet.aleo")
        for age in range(E + 2):
            ok, _, o = execute("seed_k", [f"{age}u32", f"{K[age]}u128"], DEV_KEY)
            assert ok, o[-1500:]
        log(f"k table seeded for ages 0..{E+1}")

        # ── wallets: real accounts, funded for fees, each minted one 1,000 AGC record ──
        accts = [account(rnd(6, w) & ((1 << 62) - 1)) for w in range(n)]
        for w, (_, addr) in enumerate(accts):
            ok, _, o = execute("credits.aleo/transfer_public", [addr, "20000000u64"], DEV_KEY)
            assert ok, o[-1500:]
        log(f"{n} accounts created and funded")
        wallets = [deque() for _ in range(n)]
        for g in range(0, n, 8):
            ok, tx, o = execute("mint8", [accts[g + i][1] for i in range(8)], DEV_KEY)
            assert ok, o[-1500:]
            for i, ct in enumerate(records(tx)):
                wallets[g + i].append(dict(a=A0, st=0, rec=decrypt(ct, accts[g + i][0])))
        log("genesis: every wallet holds one 1,000 AGC Note record")

        # ── the payment plan ──
        t_pay, paid = 0.0, 0
        for e in range(1, E + 1):
            ok, _, o = execute("set_epoch", [f"{e}u32"], DEV_KEY)
            assert ok, o[-1500:]
            for w in range(n):
                if not wallets[w] or wallets[w][0]["st"] >= e:
                    continue
                note = wallets[w].popleft()
                p = plan_spend(w, e, note["a"], note["st"], n, K)
                ts = time.time()
                ok, tx, o = execute("pay", [note["rec"], f"{e}u32", f"{p['k']}u128", f"{p['age']}u32",
                                            f"{p['city']}u32", accts[p["to"]][1], f"{p['v']}u64"], accts[w][0])
                t_pay += time.time() - ts
                assert ok, (w, e, o[-2500:])
                paid_ct, back_ct = records(tx)
                wallets[p["to"]].append(dict(a=p["v"], st=e, rec=decrypt(paid_ct, accts[p["to"]][0])))
                wallets[w].append(dict(a=p["change"], st=e, rec=decrypt(back_ct, accts[w][0])))
                paid += 1
                log(f"  payment {paid}: wallet {w} -> {p['to']}, city {p['city']}, owed {p['owed']}, {time.time()-ts:.0f}s")
            log(f"epoch {e}: {paid} payments on chain")

        # ── checks: read the chain's own city counters back ──
        ref, notes_ref = rules.reference_ledger(n, E)
        touched = sorted({city(w) for w in range(n)})
        onchain = {c: (mapping("city_in", f"{c}u32") or 0) for c in touched}
        same = all(onchain[c] == ref[c] for c in touched) and sum(onchain.values()) == sum(ref)
        notes = sum(nt["a"] for q in wallets for nt in q)
        # each wallet's records, decrypted, must hold exactly what the rules say
        record_amounts_ok = all(int(re.search(r"amount: (\d+)u64", nt["rec"]).group(1)) == nt["a"]
                                for q in wallets for nt in q)
        res = dict(wallets=n, epochs=E, payments=paid, seconds=round(time.time() - t0, 1),
                   per_payment_s=round(t_pay / paid, 2), cities_touched=len(touched),
                   city_sum_onchain=sum(onchain.values()),
                   conservation="PASS" if notes + sum(onchain.values()) == n * A0 else "FAIL",
                   records_match_rules="PASS" if record_amounts_ok else "FAIL",
                   onchain_matches_reference_rules="PASS" if same else "FAIL")

        if negative:
            neg = {}
            w = next(i for i in range(n) if wallets[i])
            note = wallets[w][0]
            e = E + 1
            execute("set_epoch", [f"{e}u32"], DEV_KEY)
            p = plan_spend(w, e, note["a"], note["st"], n, K)
            c0 = mapping("city_in", f"{p['city']}u32") or 0
            args = lambda k: [note["rec"], f"{e}u32", f"{k}u128", f"{p['age']}u32", f"{p['city']}u32",
                              accts[p["to"]][1], f"{p['v']}u64"]
            ok, _, o = execute("pay", args(p["k"] + 1), accts[w][0])        # a k the table does not hold
            neg["wrong_k"] = "ACCEPT" if ok else "REJECT"
            neg["city_unchanged_after_wrong_k"] = (mapping("city_in", f"{p['city']}u32") or 0) == c0
            ok, _, o = execute("pay", args(p["k"]), accts[w][0])            # honest
            neg["honest"] = "ACCEPT" if ok else "REJECT: " + o[-300:]
            ok, _, o = execute("pay", args(p["k"]), accts[w][0])            # the same record again
            neg["double_spend"] = "ACCEPT" if ok else "REJECT"
            res["negative_tests"] = neg

        print(json.dumps(res, indent=1))
        open(os.path.join(HERE, f"result_{n}x{E}.json"), "w").write(json.dumps(res, indent=1))
    finally:
        dn.terminate()


if __name__ == "__main__":
    main()
