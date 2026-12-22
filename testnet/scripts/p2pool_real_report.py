#!/usr/bin/env python3
"""Story 19.16 (D-834): the record of the real-P2Pool run, from the chains' own answers.

    python3 testnet/scripts/p2pool_real_report.py [--results testnet/results/story-19-16] [--out README.md]

Reads only what the run kept (testnet/scripts/p2pool_real.sh writes it):
  step2/run/final/monerod_get_info.json, monerod_headers.json   monerod's own answers at the end of the run
  step2/run/final/agc_tip.json                                  the node's /get_agc_tip at the end of the run
  step2/run/series.jsonl                                        monerod's height and difficulty, the node's tip and the aux_diff it served, every 30 s
  step2/run/agc-node-merge-mining.log                           the node's merge-mining log lines ("merge-mined block accepted from P2Pool", refusals)
  step2/run/tap.jsonl                                           every request P2Pool made of the node's merge-mining port and the node's answer
  step2/run/p2pool.log[.gz]                                     P2Pool's lines for found blocks and submitted solutions
  step2/run/meta.json, step2/versions.json                      the command, the rung, the programs' sha256s and versions, the machine
  step1.md, step1/, step2/attemptN.md, pins.md, reward-split.md, notes.md   linked or included as they are
and writes the README (a table and the verdict line). Every count it prints is a count of lines or answers in those files; nothing is estimated.
"""
import argparse
import gzip
import json
import os
import re
import sys
from collections import Counter, OrderedDict

P2_LINE = re.compile(r"^(?:[A-Z]+\s+)?(?P<ts>\d{4}-\d\d-\d\d \d\d:\d\d:\d\d\.\d+) (?P<cat>\S+) (?P<msg>.*)$")
MAIN_FOUND = re.compile(r"client (?P<client>\S+)(?: user \S+)? found a mainchain block at height (?P<h>\d+), submitting it")
AUX_FOUND = re.compile(r"client (?P<client>\S+)(?: user \S+)? found an aux block for chain_id (?P<id>[0-9a-f]+), diff (?P<diff>\d+), submitting it")
BLOCK_ACCEPTED = re.compile(r"submit_block: BLOCK ACCEPTED at height (?P<h>\d+) and difficulty = (?P<d>\d+)")
BLOCK_REFUSED = re.compile(r"submit_block: daemon returned error: '(?P<e>[^']*)'")
AUX_SUBMIT_OK = re.compile(r"merge_mining_submit_solution to (?P<host>\S+): (?P<status>.*)$")
AUX_SUBMIT_FAIL = re.compile(r"merge_mining_submit_solution to (?P<host>\S+) failed: (?P<msg>.*)$|couldn't submit merge mining solution to (?P<host2>\S+), error (?P<err>.*)$")
TEMPLATE = re.compile(r"final reward = (?P<r>[0-9.]+) XMR, weight = (?P<w>\d+), outputs = (?P<o>\d+), (?P<n>\d+) of (?P<m>\d+) transactions included")
NODE_ACCEPTED = re.compile(r"merge-mined block accepted from P2Pool: height (?P<h>\d+), block (?P<hash>[0-9a-f]{64})")
NODE_REFUSED = re.compile(r"the node refused a solution for height (?P<h>\d+) \((?P<cls>[^)]*)\): (?P<why>.*?)(?: // \S+)?$")


SAME_SHARE_SECONDS = 0.005


def seconds(ts):
    """'2026-12-11 16:07:06.7680' -> seconds since the epoch of that day's date, as a float; None if it is not a timestamp."""
    m = re.match(r"^(\d{4})-(\d\d)-(\d\d) (\d\d):(\d\d):(\d\d(?:\.\d+)?)$", ts or "")
    if not m:
        return None
    y, mo, d, h, mi, sec = m.groups()
    import datetime
    try:
        days = datetime.date(int(y), int(mo), int(d)).toordinal()      # a real day count: a month end or midnight is a true difference
    except ValueError:
        return None
    return days * 86400 + int(h) * 3600 + int(mi) * 60 + float(sec)


def read_lines(path):
    """The lines of a file or of its .gz; [] if neither is there."""
    for p in (path, path + ".gz"):
        if os.path.exists(p):
            opener = gzip.open if p.endswith(".gz") else open
            with opener(p, "rt", encoding="utf-8", errors="replace") as f:
                return f.read().splitlines()
    return []


def read_json(path, default=None):
    try:
        with open(path, encoding="utf-8") as f:
            return json.load(f)
    except (OSError, ValueError):
        return default


def read_jsonl(path):
    out = []
    for line in read_lines(path):
        line = line.strip()
        if not line:
            continue
        try:
            out.append(json.loads(line))
        except ValueError:
            pass
    return out


def parse_p2pool(lines):
    """P2Pool's own lines: found blocks, monerod's verdict on each submit, the aux submits and their answers.

    An aux block is "also a Monero block" when the share that found it is the share P2Pool logged a mainchain block for just before it: P2Pool
    checks the mainchain difficulty first and the aux difficulty second for ONE share (stratum_server.cpp:428-450 at the pin), so the two lines
    of one share are lines of the same client logged within a few milliseconds of each other (SAME_SHARE_SECONDS)."""
    r = {"main_found": [], "monero_accepted": [], "monero_refused": [], "aux_found": [], "aux_also_monero": 0, "aux_only": 0,
         "aux_submit_ok": Counter(), "aux_submit_failed": Counter(), "templates": []}
    last_main = None   # (ts, client) of the last mainchain-found line
    for raw in lines:
        m = P2_LINE.match(raw)
        ts, msg = (m.group("ts"), m.group("msg")) if m else ("", raw)
        t = seconds(ts)
        x = MAIN_FOUND.search(msg)
        if x:
            r["main_found"].append(int(x.group("h")))
            last_main = (t, x.group("client"))
            continue
        x = AUX_FOUND.search(msg)
        if x:
            both = (last_main is not None and t is not None and last_main[0] is not None and last_main[1] == x.group("client")
                    and 0 <= t - last_main[0] <= SAME_SHARE_SECONDS)
            if both:
                last_main = None      # one mainchain line pairs with one aux line
            r["aux_found"].append({"ts": ts, "diff": int(x.group("diff")), "also_monero": both})
            r["aux_also_monero" if both else "aux_only"] += 1
            continue
        x = TEMPLATE.search(msg)
        if x:
            r["templates"].append({"ts": ts, "weight": int(x.group("w")), "outputs": int(x.group("o")), "txs": int(x.group("n"))})
            continue
        x = BLOCK_ACCEPTED.search(msg)
        if x:
            r["monero_accepted"].append({"height": int(x.group("h")), "difficulty": int(x.group("d"))})
            continue
        x = BLOCK_REFUSED.search(msg)
        if x:
            r["monero_refused"].append(x.group("e"))
            continue
        x = AUX_SUBMIT_FAIL.search(msg)
        if x:
            r["aux_submit_failed"][(x.group("msg") or x.group("err") or "").strip()] += 1
            continue
        x = AUX_SUBMIT_OK.search(msg)
        if x:
            r["aux_submit_ok"][x.group("status").strip()] += 1
    return r


def parse_node(lines):
    acc, ref = [], []
    for raw in lines:
        x = NODE_ACCEPTED.search(raw)
        if x:
            acc.append({"height": int(x.group("h")), "hash": x.group("hash")})
            continue
        x = NODE_REFUSED.search(raw)
        if x:
            ref.append({"height": int(x.group("h")), "class": x.group("cls"), "why": x.group("why")})
    return {"accepted": acc, "refused": ref}


def parse_tap(records):
    """Per method: how many requests, how many answers of each JSON-RPC error code (with the node's texts), how many accepted submits."""
    by_method = OrderedDict()
    errors = OrderedDict()
    accepted = 0
    labels = Counter()
    relay_errors = 0
    for r in records:
        if r.get("relay_error"):
            relay_errors += 1          # DW-2325: the relay could not reach its upstream for this request
        meth = r.get("method") or "(none)"
        by_method[meth] = by_method.get(meth, 0) + 1
        err = r.get("error")
        if isinstance(err, dict):
            code = err.get("code")
            texts = errors.setdefault(code, Counter())
            texts[str(err.get("message", ""))] += 1
        if meth == "merge_mining_submit_solution" and r.get("status") == "accepted":
            accepted += 1
        if meth == "merge_mining_get_aux_block" and "address_len" in r:
            labels[r["address_len"]] += 1
    return {"by_method": by_method, "errors": errors, "submit_accepted": accepted, "label_lengths": labels, "relay_errors": relay_errors}


def utc_epoch(ts):
    """'2026-12-11 16:07:06.7680' (P2Pool's log, UTC) -> seconds since 1970; None if it is not a timestamp."""
    import datetime
    try:
        return datetime.datetime.strptime(ts, "%Y-%m-%d %H:%M:%S.%f").replace(tzinfo=datetime.timezone.utc).timestamp()
    except (TypeError, ValueError):
        return None


def refresh_to_accept(templates, tap_records):
    """For each solution the node answered `accepted` (the tap's time of the answer), the seconds since P2Pool's last Monero template before it."""
    tt = sorted(t for t in (utc_epoch(x.get("ts")) for x in templates) if t is not None)
    out = []
    for r in tap_records:
        if r.get("method") == "merge_mining_submit_solution" and r.get("status") == "accepted" and isinstance(r.get("t"), (int, float)):
            before = [t for t in tt if t <= r["t"]]
            if before:
                out.append(r["t"] - before[-1])
    return out


def at_times(series, start_t, key):
    """The value of `key` (a function of one sample) at the start, at one hour and at the end; at one hour only if the run lasted that long."""
    if not series:
        return None, None, None, False
    first, last = series[0], series[-1]
    hour = [s for s in series if s.get("t", 0) >= start_t + 3600]
    if hour:
        return key(first), key(hour[0]), key(last), True
    mid = series[len(series) // 2]
    return key(first), key(mid), key(last), False


def build(results):
    run = os.path.join(results, "step2", "run")
    meta = read_json(os.path.join(run, "meta.json"), {}) or {}
    versions = meta.get("versions") or read_json(os.path.join(results, "step2", "versions.json"), {}) or {}
    series = read_jsonl(os.path.join(run, "series.jsonl"))
    p2 = parse_p2pool(read_lines(os.path.join(run, "p2pool.log")))
    node = parse_node(read_lines(os.path.join(run, "agc-node-merge-mining.log")))
    tap = parse_tap(read_jsonl(os.path.join(run, "tap.jsonl")))
    tap_records = read_jsonl(os.path.join(run, "tap.jsonl"))
    latencies = refresh_to_accept(p2["templates"], tap_records)
    submit_bytes = [r["req_bytes"] for r in tap_records if r.get("method") == "merge_mining_submit_solution" and isinstance(r.get("req_bytes"), int)]
    long_label = {"chars": (read_json(os.path.join(run, "long_label.json"), {}) or {}).get("label_chars"),
                  "tap": parse_tap(read_jsonl(os.path.join(run, "tap-longlabel.jsonl")) or read_jsonl(os.path.join(run, "long_label_requests.jsonl")))}
    info = (read_json(os.path.join(run, "final", "monerod_get_info.json"), {}) or {}).get("result", {})
    headers = read_json(os.path.join(run, "final", "monerod_headers.json"), []) or []
    tip = read_json(os.path.join(run, "final", "agc_tip.json"), {}) or {}
    start_h = (series[0].get("monerod") or {}).get("height") if series else None
    end_h = info.get("height")
    mon_delta = (end_h - start_h) if isinstance(end_h, int) and isinstance(start_h, int) else None
    mon_acc = len(p2["monero_accepted"])
    agc_acc = len(node["accepted"])
    tip_h = tip.get("height") if tip.get("has_tip") else None
    monero_heights_held = sum(1 for a in p2["monero_accepted"] if isinstance(end_h, int) and a["height"] < end_h)
    t0 = series[0]["t"] if series else 0
    md = at_times(series, t0, lambda s: (s.get("monerod") or {}).get("difficulty"))
    ad = at_times(series, t0, lambda s: s.get("aux_diff"))
    # DW-2324 (Vikram V19.16-1..3): a share the node refused as already accepted (-32002) is a "found" line that never became an AGC block
    dup = sum(p2["aux_submit_failed"].values())    # P2Pool's own "failed to submit" lines: a found share the node did not turn into a block (the real run: -32002 already accepted, once)
    aux_only_accepted = max(0, p2["aux_only"] - dup)
    heights = [a["height"] for a in node["accepted"]]
    consecutive = heights == list(range(1, len(heights) + 1)) if heights else True
    tip_is_last = bool(node["accepted"]) and tip.get("hash") == node["accepted"][-1]["hash"]
    return {"aux_duplicates": dup, "aux_only_accepted": aux_only_accepted, "heights_consecutive": consecutive, "tip_is_last_accepted": tip_is_last,
            "meta": meta, "versions": versions, "series": series, "p2": p2, "node": node, "tap": tap, "info": info, "headers": headers, "tip": tip,
            "start_h": start_h, "end_h": end_h, "mon_delta": mon_delta, "mon_acc": mon_acc, "agc_acc": agc_acc, "tip_h": tip_h,
            "monero_heights_held": monero_heights_held, "monero_diff": md, "aux_diff": ad,
            "submit_bytes": submit_bytes, "long_label": long_label, "latencies": latencies}


def verdict(b):
    """The verdict line, in the words of the spec's Boundaries: 'each chain accepted its own', or what was not shown."""
    if not b["meta"].get("rung"):
        return "NOT SHOWN: P2Pool never started its merge-mining client on any rung (the attempts below say why); no block was mined."
    missing = []
    if b["mon_acc"] < 1:
        missing.append("no Monero block was accepted by monerod")
    elif b["mon_delta"] != b["mon_acc"]:
        missing.append(f"monerod's height moved by {b['mon_delta']} but P2Pool logged {b['mon_acc']} accepted blocks")
    if b["agc_acc"] < 1:
        missing.append("no AGC solution was accepted by the node")
    elif b["tip_h"] != b["agc_acc"]:
        missing.append(f"the node's tip is at height {b['tip_h']} but it logged {b['agc_acc']} accepted solutions")
    if b["p2"]["aux_only"] < 1:
        missing.append("no AGC block came from a share that was not a Monero block")
    if b["p2"]["aux_also_monero"] < 1:
        missing.append("no Monero block also met AGC's difficulty")
    if b["agc_acc"] >= 1 and b["p2"]["aux_also_monero"] + b["aux_only_accepted"] != b["agc_acc"]:
        missing.append(f"the aux blocks P2Pool logged ({b['p2']['aux_also_monero']} also a Monero block + {b['aux_only_accepted']} not, after {b['aux_duplicates']} refused duplicate share(s)) "
                       f"do not add up to the {b['agc_acc']} solutions the node accepted")
    if b["mon_acc"] >= 1 and b["p2"]["aux_also_monero"] != b["mon_acc"]:
        missing.append(f"P2Pool paired {b['p2']['aux_also_monero']} aux blocks with a mainchain block (by log time, not by hash) but monerod accepted {b['mon_acc']} Monero blocks")
    if b["agc_acc"] >= 1 and not b["heights_consecutive"]:
        missing.append("the node's accepted heights are not 1, 2, 3 ... without a repeat or a gap")
    if b["agc_acc"] >= 1 and not b["tip_is_last_accepted"]:
        missing.append("the node's tip hash is not the last accepted block's hash")
    if b["tap"].get("relay_errors"):
        missing.append(f"the tap relay could not reach its upstream {b['tap']['relay_errors']} time(s): the request record is incomplete")
    diffs = [d for d in b["monero_diff"][:3] if d is not None]
    if len(set(diffs)) < 2:
        missing.append("monerod's difficulty did not move across the three readings")
    rung = b["meta"].get("rung", "")
    on = " (⚠️ on rung " + rung + ", which is NOT the spec's configuration: P2Pool reached monerod through the netflag relay)" if "relay" in rung else ""
    if not missing:
        return "EACH CHAIN ACCEPTED ITS OWN" + on + "."
    if b["mon_acc"] >= 1 and b["agc_acc"] >= 1 and b["mon_delta"] == b["mon_acc"] and b["tip_h"] == b["agc_acc"]:
        return "EACH CHAIN ACCEPTED ITS OWN" + on + ", with gaps: " + "; ".join(missing) + "."
    return "NOT SHOWN" + on + ": " + "; ".join(missing) + "."


def fmt(v):
    return "n/a" if v is None else (f"{v:,}" if isinstance(v, int) else str(v))


def render(results, b):
    m, v = b["meta"], b["versions"]
    L = []
    L.append("# Story 19.16: the real P2Pool, xmrig and monerod against agc_node (D-834) `[CANDIDATE]`")
    L.append("")
    L.append("Written by `testnet/scripts/p2pool_real_report.py` from what the run kept beside this file; every number is a count of lines or answers in those files. "
             "Nothing here clears I-9; a run that works is evidence about this one setup, not proof that a launch pool will.")
    L.append("")
    L.append(f"**Verdict: {verdict(b)}**")
    L.append("")
    L.append("| | |")
    L.append("|---|---|")
    rows = [
        ("command", f"`{m.get('command', 'n/a')}`"),
        ("rung the run used", m.get("rung") or "none"),
        ("start, end (UTC)", f"{m.get('start', 'n/a')}, {m.get('end', 'n/a')}"),
        ("stopped because", m.get("stop_reason", "n/a")),
        ("commit", f"`{v.get('repo_head', 'n/a')}` ({v.get('repo_uncommitted_lines', 'n/a')} lines of `git status --porcelain`)"),
        ("machine", json.dumps(v.get("machine", {}))),
        ("agc_node sha256", f"`{v.get('agc_node_sha256', 'n/a')}` (LocalNet, `localnet-free-difficulty`)"),
        ("P2Pool", f"`{v.get('p2pool_version', 'n/a')}`, sha256 `{v.get('p2pool_sha256', 'n/a')}` (the maintainer's release binary, unmodified)"),
        ("xmrig", f"`{v.get('xmrig_version', 'n/a')}`, sha256 `{v.get('xmrig_sha256', 'n/a')}`, {m.get('xmrig_threads', 'n/a')} threads, RandomX {m.get('randomx_mode', 'n/a')} mode"),
        ("monerod", f"`{v.get('monerod_version', 'n/a')}`, sha256 `{v.get('monerod_sha256', 'n/a')}`, `--{m.get('monero_chain', 'n/a')}` at natural difficulty"),
        ("sidechain min_diff", fmt(m.get("sidechain_min_diff"))),
        ("Monero blocks accepted by monerod (P2Pool's `BLOCK ACCEPTED` lines)", fmt(b["mon_acc"])),
        ("monerod's height: start, end, moved by", f"{fmt(b['start_h'])}, {fmt(b['end_h'])}, {fmt(b['mon_delta'])}"),
        ("Monero blocks found by P2Pool / refused by monerod", f"{len(b['p2']['main_found'])} / {len(b['p2']['monero_refused'])}"),
        ("AGC solutions the node answered accepted (its log; the tap's `status: accepted`)", f"{b['agc_acc']}; {b['tap']['submit_accepted']}"),
        ("the node's tip height at the end", fmt(b["tip_h"])),
        ("aux blocks the node accepted: also a Monero block / not a Monero block (the pairing is by P2Pool's log time, within 5 ms, NOT by block hash; shares the node refused as already accepted, -32002, are left out of the second number)",
         f"{b['p2']['aux_also_monero']} / {b['aux_only_accepted']} (P2Pool logged {b['p2']['aux_only']} not-Monero aux finds, {b['aux_duplicates']} refused as a duplicate)"),
        ("monerod difficulty: start, " + ("one hour" if b["monero_diff"][3] else "mid-run (the run was shorter than an hour)") + ", end",
         ", ".join(fmt(x) for x in b["monero_diff"][:3])),
        ("the node's aux_diff: start, " + ("one hour" if b["aux_diff"][3] else "mid-run") + ", end", ", ".join(fmt(x) for x in b["aux_diff"][:3])),
        ("non-loopback listeners at the end", m.get("nonloopback_listeners") or "none"),
    ]
    for k, val in rows:
        L.append(f"| {k} | {val} |")
    L.append("")
    L.append("## The node's refusals (the tap's request log: the node's own texts)")
    L.append("")
    if b["tap"]["errors"]:
        L.append("| code | count | text |")
        L.append("|---|---|---|")
        for code, texts in b["tap"]["errors"].items():
            for text, n in texts.most_common(8):
                L.append(f"| {code} | {n} | {text.replace('|', '/')[:300]} |")
    else:
        L.append("None recorded.")
    L.append("")
    L.append(f"Requests by method: `{json.dumps(b['tap']['by_method'])}`; label lengths P2Pool sent with `merge_mining_get_aux_block`: `{dict(b['tap']['label_lengths'])}`.")
    if b["node"]["refused"]:
        L.append("")
        L.append("The node's own log, refused solutions: " + "; ".join(f"height {r['height']} ({r['class']})" for r in b["node"]["refused"][:20]))
    if b["p2"]["monero_refused"]:
        L.append("")
        L.append("monerod refused (P2Pool's `submit_block: daemon returned error`): " + "; ".join(sorted(set(b["p2"]["monero_refused"])))[:600])
    if b["p2"]["aux_submit_failed"]:
        L.append("")
        L.append("P2Pool's own words on failed aux submits: " + "; ".join(f"{k!r} x{n}" for k, n in b["p2"]["aux_submit_failed"].most_common(8)))
    L.append("")
    L.append("## The long-form facts (T5)")
    L.append("")
    t = b["p2"]["templates"]
    if t:
        outs = Counter(x["outputs"] for x in t)
        L.append(f"- P2Pool's Monero templates (its `BlockTemplate final reward` lines): {len(t)}; outputs per coinbase {dict(sorted(outs.items()))}; "
                 f"the template weight (the coinbase's own weight when no transaction is included) {min(x['weight'] for x in t):,} to {max(x['weight'] for x in t):,}. "
                 "AGC's bound on the coinbase prefix is `MAX_MONERO_COINBASE_PREFIX_SIZE` = 44,052 bytes (1,000 outputs); see `reward-split.md` (e) for how far P2Pool can go.")
    else:
        L.append("- P2Pool's Monero templates: none logged.")
    sb = b["submit_bytes"]
    L.append(f"- `merge_mining_submit_solution` request bodies: {len(sb)}" + (f", {min(sb):,} to {max(sb):,} bytes" if sb else "") +
             ". The stored size of AGC's `pow_data` per block is not read by this run (the node exposes no such figure).")
    lat = sorted(b["latencies"])
    if lat:
        L.append(f"- From P2Pool's last Monero template to the node's `accepted` answer (P2Pool's log time to the tap's time; {len(lat)} solutions): "
                 f"min {lat[0]:.3f} s, median {lat[len(lat) // 2]:.3f} s, max {lat[-1]:.3f} s.")
    else:
        L.append("- From a Monero template to an accepted AGC solution: no accepted solution with a template before it.")
    stale = b["tap"]["errors"].get(-32003)
    L.append("- A solution for a template the node no longer held (`-32003`): " + (f"{sum(stale.values())} answered so ({'; '.join(stale)})" if stale else "none answered so in this run") + ".")
    L.append(f"- The node's `aux_diff` as served (start, mid or one hour, end): {', '.join(fmt(x) for x in b['aux_diff'][:3])}; the sidechain's `min_diff` {fmt(m.get('sidechain_min_diff'))}.")
    ll = b["long_label"]
    if ll["chars"] is not None:
        lt = ll["tap"]
        errs = "; ".join(f"{code}: {text} (x{n})" for code, texts in lt["errors"].items() for text, n in texts.most_common(3)) or "none"
        L.append(f"- The long label (D-858): P2Pool given the throwaway wallet's {ll['chars']:,}-character pair address as its `--merge-mine` label for 60 s. "
                 f"Label lengths it then sent: `{dict(lt['label_lengths'])}`; the node's answers: {errs} (`step2/run/tap-longlabel.jsonl`, `p2pool-longlabel.log`).")
    else:
        L.append("- The long label: not observed in this run.")
    L.append("")
    L.append("## Files")
    L.append("")
    for name, what in [("pins.md", "T0: the pins, the signatures checked, the probes"), ("step1.md", "step 1: P2Pool's Tari mode against agc_node"),
                       ("reward-split.md", "T6 (LS-8): how P2Pool treats an aux chain's reward, and the coinbase bound"),
                       ("step2", "step 2: one attemptN.md per rung, `run/` the mining run's logs and the chains' final answers")]:
        if os.path.exists(os.path.join(results, name)):
            L.append(f"- [`{name}`]({name}): {what}")
    for d in ("step1", "step2"):
        p = os.path.join(results, d)
        if os.path.isdir(p):
            att = sorted(f for f in os.listdir(p) if re.match(r"attempt\d+\.md$", f))
            if att:
                L.append(f"- {d} rungs: " + ", ".join(f"[`{a}`]({d}/{a})" for a in att))
    L.append("")
    L.append("## What this does not claim")
    L.append("")
    L.append("One machine, loopback, one miner, one P2Pool node with no peers on a private sidechain: it shows that the real P2Pool, xmrig and monerod and AGC's node "
             "agree on one coinbase at natural difficulty. It is not propagation, not a pool of many miners, and P2Pool's payouts and p2p network are not exercised. "
             "The AGC side is LocalNet's free-difficulty profile (Story 19.13b), whose difficulty starts at 1 and rises at most 1.010 a block.")
    notes = os.path.join(results, "notes.md")
    if os.path.exists(notes):
        L.append("")
        with open(notes, encoding="utf-8") as f:
            L.append(f.read().rstrip())
    return "\n".join(L) + "\n"


def main(argv=None):
    here = os.path.dirname(os.path.abspath(__file__))
    ap = argparse.ArgumentParser(description=__doc__, formatter_class=argparse.RawDescriptionHelpFormatter)
    ap.add_argument("--results", default=os.path.join(here, "..", "results", "story-19-16"))
    ap.add_argument("--out", default=None, help="default: <results>/README.md")
    a = ap.parse_args(argv)
    b = build(a.results)
    out = a.out or os.path.join(a.results, "README.md")
    with open(out, "w", encoding="utf-8") as f:
        f.write(render(a.results, b))
    print(verdict(b))
    return 0


if __name__ == "__main__":
    sys.exit(main())
