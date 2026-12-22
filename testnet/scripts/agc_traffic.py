#!/usr/bin/env python3
"""Story 22.20 (D-836): the live traffic driver. Wallets with behaviour profiles pay on the private network, and the driver WRITES the
ground truth (`agc-linkage-truth-v1`) from each build's answer, saved before submission. [RESEARCH-GRADE] [CANDIDATE]; nothing clears I-9.

  agc_traffic.py cost    --prove-seconds S [--parallel P] [--epochs E] [--budget-hours H]     arithmetic only: what each volume costs
  agc_traffic.py measure                                                                      one REAL payment on the running network: the prover's wall time
  agc_traffic.py run     --volume N --epochs E [--parallel P] [--miner-style bulk|dribble] --out DIR

It imports `agc_live.py`'s helpers (never forks them) and the profiles of `bench/traffic_profiles/` (the SAME `PeopleProfile` the model mode uses:
its `plan` picks which wallets pay in an epoch, its `pay_amount` the amount, its roster-weighted city law the city).

WHAT THE LIVE RUN CAN AND CANNOT DO (the wallet tool `agc_pay` is not changed, and neither is any file under node/ or wallet/):
  * `agc_pay build` chooses the note itself and spends only a wallet's matured COINBASE or RELEASE notes. So the driver keeps ONE funded coinbase per
    wallet: the note a wallet spends is then known at the moment it builds, and the truth is written from `held`, never from keys afterwards.
  * live: amounts (the profile's, capped by the note), cities by population (`--city`), one coinbase and one payment per wallet. The payers are a uniform
    random draw: every live note is a coinbase with one age-independent hazard, so `--miner-style` and holding times have NO effect live.
    NOT live (model mode only): miner styles, holding times, change re-spend (agc_pay cannot spend a change note), Foundation payees
    and award workers' sweeps (they need the LocalNet signer build and awards: not driven here), two-input payments.
  * the observer's input is built by `export_chain`: payments' wire bytes parsed by `model.parse_payment_wire`, the included height from the node's
    `status`, each block's `note_root` read from the kept block file's header (bytes 50..82), the driver's own coinbase notes as the public notes. It
    is NOT the node's public routes (GetAgcBlockRange...): no gRPC reader was built, and filler coinbases (unspent, never in the truth) are omitted.
"""
from __future__ import annotations

import argparse
import hashlib
import json
import math
import random
import subprocess
import sys
import time
from pathlib import Path

HERE = Path(__file__).resolve().parent
sys.path.insert(0, str(HERE))
sys.path.insert(0, str(HERE.parent.parent / "bench" / "traffic_profiles"))
sys.path.insert(0, str(HERE.parent.parent / "bench" / "linkage_observer"))

CANNOT_SHOW = ("STORY 22.20: real people choose differently; these profiles are assumptions written by the project, not observed behaviour; "
               "a private network of ten nodes on one machine has no real latency or population.")
# MEASURED on this network (2026-12-06): every block that carried payments was 40,976 B, 52 payments (blocks of 520 B empty); an epoch is BLOCKS_PER_EPOCH = 10 blocks
# on LocalNet, so one epoch carries at most about 520 payments and 1,000 an epoch does NOT fit (the first attempt left a payment "unknown" after 10 blocks).
BLOCK_PAYMENTS_MEASURED = 52
# Story 24.7a (D-907): that measurement was made with 778 B payments, and a block took 40,456 B of them (52 x 778) on top of its 520 B. A payment is now 751 B, or
# 1,551 B when its flag is 1, as every wallet-built payment is (pair state is not kept between processes), so the same bytes carry fewer: this is the byte
# budget the old measurement implies, and the count is that budget over the payment's real length. RE-MEASURE it on the new chain before trusting a capacity.
BLOCK_PAYMENT_BYTES_MEASURED = BLOCK_PAYMENTS_MEASURED * 778


def block_payments_at(wire_bytes: int) -> int:
    """How many payments of `wire_bytes` the measured block budget carries."""
    return BLOCK_PAYMENT_BYTES_MEASURED // wire_bytes


def plan_cmd(a) -> int:
    import cost
    p = cost.plan(a.prove_seconds, a.parallel, a.epochs, a.budget_hours)
    print(json.dumps(p, indent=1))
    for r in p["rows"]:
        print(f"{r['volume_per_epoch']:>6} an epoch x {r['epochs']} epochs = {r['payments']:>6} real proofs at {r['prove_seconds']} s / {r['parallel']} parallel: "
              f"{r['hours']:.2f} h; {'RUN' if r['fits_budget_cumulative'] else 'NOT RUN (over the budget): model mode only'}")
    return 0


def _prover_time(L, net, wdir: Path) -> tuple[float, dict]:
    """Fund one wallet, mature and align it, and time `agc_pay build` for one payment. Returns (seconds, info)."""
    ka, kb = L.pay("new", "--wallet", str(wdir / "m-a.agcw")), L.pay("new", "--wallet", str(wdir / "m-b.agcw"))
    tag = "33" * 32
    fund = L.mine(net, 0, 1, coinbase=(ka["pk"], tag))
    tip = L.agc_tip(net, 0)
    want = L.filler_target(fund[-1]["height"])
    if want > tip["height"]:
        L.mine(net, 0, want - tip["height"])
    tip = L.require_single_tip(net, "after funding", timeout=120)
    t0 = time.monotonic()
    built = L.pay("build", "--wallet", str(wdir / "m-a.agcw"), "--to-wallet", str(wdir / "m-b.agcw"), "--amount", str(10 * 10**9), "--city", "7",
                  "--kept-blocks", str(L.kept_blocks_of(net, 0)), "--tip-height", str(tip["height"]), "--tip-hash", tip["hash"],
                  "--out-dir", str(wdir / "m-out"), "--count", "1")
    dt = time.monotonic() - t0
    return dt, dict(wire_bytes=built["payments"][0]["wire_bytes"], notes_held=built["notes_held"], tip=tip["height"])


def measure_cmd(a) -> int:
    import agc_live as L
    net = L.A.Net()
    wdir = L.A.RUN / "wallets" / f"traffic-measure-{time.strftime('%Y%m%dT%H%M%S')}"
    wdir.mkdir(parents=True, exist_ok=True)
    dt, info = _prover_time(L, net, wdir)
    print(json.dumps(dict(prove_and_build_wall_seconds=round(dt, 2), **info)))
    return 0


def pick_city(rng, cum):
    import bisect
    return min(bisect.bisect_left(cum, rng.random()), len(cum) - 1)


def export_chain(payments: list[dict], coinbases: list[dict], tip: int, epoch_len: int, kept: Path) -> dict:
    """The observer's input (`agc-linkage-chain-v1`) from what is public: the payments' wire bytes, their included heights (the node's `status`), each
    block's header `note_root` (bytes 50..82 of the kept block file), and the driver's own coinbase notes. Raises ValueError for a height above 0 with no block
    file, for a coinbase or payment at a height outside 0..tip, and for a payment with no `included_height`."""
    import model
    import statement
    blocks = {}
    for h in range(0, tip + 1):
        root = "00" * 32          # the genesis (height 0) has no kept block file
        f = kept / f"{h:020}.agcblock"
        if h > 0:
            if not f.exists():
                raise ValueError(f"no kept block file for height {h} in {kept}: the export would carry a false note_root")
            root = f.read_bytes()[50:82].hex()
        blocks[h] = dict(height=h, epoch=h // epoch_len, note_root=root, public_notes=[], payments=[])
    for c in coinbases:
        if c["height"] not in blocks:
            raise ValueError(f"a coinbase at height {c['height']} is not among the exported blocks 0..{tip}")
        b = blocks[c["height"]]
        b["public_notes"].append(dict(kind="coinbase", commitment=c["commitment"], amount=c["amount"], stamp=b["epoch"]))
    for p in payments:
        if p.get("included_height") not in blocks:
            raise ValueError(f"payment {p['file']} has included_height {p.get('included_height')!r}, not among the exported blocks 0..{tip}")
        rec = model.parse_payment_wire(Path(p["file"]).read_bytes())
        b = blocks[p["included_height"]]
        rec["epoch"] = b["epoch"]
        b["payments"].append(rec)
    return dict(format=statement.FORMAT, source="live-driver", blocks=[blocks[h] for h in sorted(blocks)])


def run_cmd(a) -> int:
    import agc_live as L
    import profiles
    from truth import TruthWriter
    import cost
    import linkage_observer as lo
    from ktable import load_k_table
    import model
    if a.volume < 1 or a.parallel < 1:
        raise L.Fail("--volume and --parallel must each be at least 1")
    if (Path(a.out) / "truth.json").exists():
        raise L.Fail(f"{a.out} already holds a run: name a new --out (an earlier run's results must not be mixed with or replaced by this one)")
    net = L.A.Net()
    epoch_len, maturity = L.EPOCH_LEN, L.MATURITY
    out = Path(a.out)
    out.mkdir(parents=True, exist_ok=True)
    wdir = L.A.RUN / "wallets" / f"traffic-{time.strftime('%Y%m%dT%H%M%S')}"
    wdir.mkdir(parents=True, exist_ok=True)
    per_block = block_payments_at(L.WIRE_ONE_INPUT_FIRST)
    if a.volume > per_block * epoch_len and not a.ignore_capacity:
        raise L.Fail(f"{a.volume} payments an epoch do not fit: a block carries about {per_block} first payments ({L.WIRE_ONE_INPUT_FIRST} B each, from the {BLOCK_PAYMENT_BYTES_MEASURED} B "
                     f"a block took in the 2026-12-06 measurement) and an epoch is {epoch_len} blocks ({per_block * epoch_len} at most); --ignore-capacity to try anyway")
    pops = profiles.load_populations()
    cum = profiles.population_cumulative(pops)
    rng = random.Random(a.seed)
    V, E = a.volume, a.epochs
    if E != 1:
        # `agc_pay build` rebuilds the note tree from the kept blocks with `read_chain`, which "does not model the width penalty P, so its tree drifts from the
        # chain's" once a block carries payments (the comment above `read_spent` in agc_node/examples/agc_chain/mod.rs; seen here: 100 payments in one epoch, the next build fails at "block 512 ... different root").
        # A second epoch of payments cannot be BUILT after the first was mined. agc_pay is not changed by this story, so the live run is ONE epoch.
        raise L.Fail("the live run is one epoch (--epochs 1): agc_pay's chain mirror fails on a chain that already carries payments in bulk (read_chain, agc_chain/mod.rs); see the README")
    # the spenders: one wallet, one coinbase each (so the note a wallet spends is known when it builds). The profile's `plan` picks who pays.
    prof = profiles.PeopleProfile(V, epochs=E + 1, miner_style=a.miner_style, two_input_fraction=0.0, sweep_share=0.0, city_populations=pops)
    prof._next = 10**9          # the profile's own id counter must not collide with the wallets' ids (0..total)
    total = V + max(2, V // 2)   # a reserve so the hazard picks V among more than V eligible wallets
    say = L.say
    say(f"funding {total} wallets with one coinbase each (one block each)")
    wallets, coinbases = [], []
    tag = "33" * 32
    t0 = time.monotonic()
    for i in range(total):
        w = wdir / f"w{i}.agcw"
        k = L.pay("new", "--wallet", str(w))
        row = L.mine(net, 0, 1, coinbase=(k["pk"], tag))[-1]
        wallets.append(dict(i=i, file=str(w), pk=k["pk"], funded_height=row["height"]))
        prof.kind[i], prof.born[i] = "coinbase", None
    fund_s = time.monotonic() - t0
    recip = wdir / "recipient.agcw"          # a recipient address; the outputs are never spent (agc_pay cannot spend a received note)
    L.pay("new", "--wallet", str(recip))
    tw, built_rows, spent = TruthWriter(), [], set()
    tip = L.agc_tip(net, 0)["height"]
    prove_times = []
    for e in range(E):
        # align: the tip is the last block of an epoch, so the next 10 blocks are ONE epoch and every payment names it
        tip = L.agc_tip(net, 0)["height"]
        target = ((tip + 1 + epoch_len - 1) // epoch_len) * epoch_len - 1
        if e == 0:
            target = max(target, wallets[-1]["funded_height"] + maturity)
            target = ((target + 1 + epoch_len - 1) // epoch_len) * epoch_len - 1
        if target > tip:
            L.mine(net, 0, target - tip)
        tipinfo = L.require_single_tip(net, "before the epoch", timeout=a.settle)
        cur_epoch = (tipinfo["height"] + 1) // epoch_len
        old = [w["i"] for w in wallets if w["i"] not in spent and w["funded_height"] // epoch_len < cur_epoch and w["funded_height"] + maturity <= tipinfo["height"]]
        for i in old:
            prof.born[i] = wallets[i]["funded_height"] // epoch_len
        chosen = [ins[0] for ins in prof.plan(cur_epoch, old, [], rng)]
        say(f"epoch {cur_epoch}: {len(chosen)} payments chosen of {len(old)} eligible wallets")
        jobs = []
        for i in chosen:
            city = pick_city(rng, cum)
            jobs.append((i, city))
        t_ep = time.monotonic()
        rows = _build_all(L, net, wallets, recip, jobs, tipinfo, wdir, a.parallel, prof, rng)
        prove_times.append(time.monotonic() - t_ep)
        for r in rows:
            pid = hashlib.sha256(Path(r["file"]).read_bytes()).hexdigest()
            tw.record(pid, 0, r["commitment"])      # the note this wallet's build chose (its only note)
            spent.add(r["i"])
            r["id"] = pid
        tw.write(out / "truth.json")                # saved before submission: a later failure does not lose the truth of proofs already built
        # offer every payment to the MINING node (node 0): a block holds what the miner's own pool holds, and relay takes time (Story 9.9's `relay` leg is
        # the propagation test, not this one); then mine the epoch's blocks
        for k, r in enumerate(rows):
            sub = L.pay("submit", "--payment", r["file"], "--node", L.grpc_of(net, 0))
            if sub.get("result") != "accepted":
                raise L.Fail(f"payment {k} refused: {sub}")
        L.mine(net, 0, epoch_len)
        L.require_single_tip(net, "after the epoch", timeout=a.settle)
        for n, r in enumerate(rows):
            st = L.pay("status", "--payment", r["file"], "--node", L.grpc_of(net, 0))
            if st["state"] != "included":
                raise L.Fail(f"a payment is {st['state']} after its epoch was mined (payment {n} of {len(rows)}; file {r['file']})")
            r["included_height"] = st["included_height"]
        built_rows += rows
        say(f"  epoch {cur_epoch}: {len(rows)} real payments included; wall {prove_times[-1]:.0f} s")
    tip = L.agc_tip(net, 0)["height"]
    cbs = [dict(height=wallets[r["i"]]["funded_height"], commitment=r["commitment"], amount=r["amount"]) for r in built_rows]
    # the funded wallets that did NOT pay: their coinbases are public notes the observer must also weigh (leaving them out would make every follow unique).
    # Read through the wallet's own scan (GetAgcPublicNotes); a coinbase not yet matured into the tree is not in the scan and is reported as missing.
    import concurrent.futures as cf

    def scan_one(w):
        copy = Path(w["file"])
        got = L.pay("scan", "--wallet", str(copy), "--node", L.grpc_of(net, 0))
        return w, got["notes"]
    idle = [w for w in wallets if w["i"] not in spent]
    missing = 0
    with cf.ThreadPoolExecutor(max_workers=a.parallel) as ex:
        for w, notes in ex.map(scan_one, idle):
            if not notes:
                missing += 1
            for n in notes:
                cbs.append(dict(height=w["funded_height"], commitment=n["commitment"], amount=n["amount"]))
    chain = export_chain(built_rows, cbs, tip, epoch_len, L.kept_blocks_of(net, 0))
    tw.write(out / "truth.json")
    (out / "chain.json").write_text(json.dumps(chain))
    kt = load_k_table()
    rep = None
    try:
        rep = lo.run_observer(chain, tw.document(), kt, V, "export", (150, 100, 100), dict(driver="agc_traffic.py", profile="people (live subset)", epochs=E, miner_style=a.miner_style), a.seed)
        rep["header"]["story_22_20_cannot_show"] = CANNOT_SHOW
        (out / "observe.json").write_text(json.dumps(rep, indent=1))
        (out / "observe.txt").write_text(CANNOT_SHOW + "\n" + lo.report.text_report(rep) + "\n")
    except Exception as ex:  # noqa: BLE001  a live run the observer cannot read is not a result: say so
        msg = f"NOT SCORED: the observer refused the exported chain: {ex}"
        (out / "observe.txt").write_text(msg + "\n")
        print(msg, file=sys.stderr)
        return 1
    roots = {b["note_root"] for b in chain["blocks"]}
    named = sum(1 for b in chain["blocks"] for p in b["payments"] if p["root"] in roots)
    summary = dict(unspent_wallet_coinbases_not_found_by_scan=missing, public_notes_exported=len(cbs), volume=V, epochs=E, payments=len(built_rows), funded_wallets=total, funding_seconds=round(fund_s), epoch_build_seconds=[round(x) for x in prove_times],
                   roots_named_found_among_block_note_roots=f"{named} of {len(built_rows)}", cannot_show=CANNOT_SHOW)
    (out / "run.json").write_text(json.dumps(summary, indent=1))
    print(json.dumps(summary))
    if named != len(built_rows):
        print(f"NOT A RESULT: only {named} of {len(built_rows)} payments name a root among the exported note_roots: the export is wrong", file=sys.stderr)
        return 1
    return 0


def _build_all(L, net, wallets, recip, jobs, tipinfo, wdir, parallel, prof, rng) -> list[dict]:
    import concurrent.futures as cf
    plans = []
    for i, city in jobs:
        # the amount is the profile's, drawn against ONE 8,796 AGC coinbase note (every live wallet holds exactly that note), so live amounts are bounded by it.
        # pay_amount returns None only when the note cannot cover the fee floor, which this note always does; if it ever did, 1 AGC is the stated fallback.
        # the fee floor at the LARGEST one-input payment, a first payment (flag 1: pair state is not kept between wallet processes, so every build is one)
        amount = prof.pay_amount(8796 * 10**9, 894 * L.WIRE_ONE_INPUT_FIRST, rng)
        if amount is None:
            amount = 10**9
        plans.append((i, city, amount))

    def one(job):
        i, city, amount = job
        w = wallets[i]
        rw = wdir / f"r{i}.agcw"           # a fresh recipient address per payment (a wallet file is locked while a command runs on it)
        L.pay("new", "--wallet", str(rw))
        built = L.pay("build", "--wallet", w["file"], "--to-wallet", str(rw), "--amount", str(amount), "--city", str(city),
                      "--kept-blocks", str(L.kept_blocks_of(net, 0)), "--tip-height", str(tipinfo["height"]), "--tip-hash", tipinfo["hash"],
                      "--out-dir", str(wdir / f"o{i}"), "--count", "1")
        if built["notes_held"] != 1:
            raise L.Fail(f"wallet {i} holds {built['notes_held']} notes: the truth would not be known")
        p = built["payments"][0]
        held = built["held"][0]
        return dict(i=i, file=p["file"], commitment=held["commitment"], amount=held["amount"], city=city, owed=p["owed"], wire_bytes=p["wire_bytes"])
    with cf.ThreadPoolExecutor(max_workers=parallel) as ex:
        return list(ex.map(one, plans))


def main(argv=None) -> int:
    ap = argparse.ArgumentParser(description=__doc__, formatter_class=argparse.RawDescriptionHelpFormatter)
    sub = ap.add_subparsers(dest="cmd", required=True)
    c = sub.add_parser("cost")
    c.add_argument("--prove-seconds", type=float, required=True)
    c.add_argument("--parallel", type=int, default=1)
    c.add_argument("--epochs", type=int, default=3)
    c.add_argument("--budget-hours", type=float, default=4.0)
    sub.add_parser("measure")
    r = sub.add_parser("run")
    r.add_argument("--volume", type=int, required=True)
    r.add_argument("--epochs", type=int, default=1)
    r.add_argument("--parallel", type=int, default=3)
    r.add_argument("--miner-style", choices=("bulk", "dribble"), default="bulk", help="recorded only: no effect live (every live note is a coinbase)")
    r.add_argument("--ignore-capacity", action="store_true")
    r.add_argument("--seed", type=int, default=1)
    r.add_argument("--settle", type=float, default=120.0)
    r.add_argument("--out", required=True)
    a = ap.parse_args(argv)
    return {"cost": plan_cmd, "measure": measure_cmd, "run": run_cmd}[a.cmd](a)


if __name__ == "__main__":
    sys.exit(main())
