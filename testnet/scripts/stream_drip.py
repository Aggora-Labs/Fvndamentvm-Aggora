#!/usr/bin/env python3
"""Story 20.9 (D-834), script 2: the STREAM DRIP. Four hostile addresses each open MAX_STREAMS_PER_ADDRESS (4) `sync_agc_headers` streams from fresh
identities and take ONE item every 59 s (just under STREAM_IDLE_LIMIT = 60 s), so the idle limit never fires: 4 x 4 = MAX_CONCURRENT_STREAMS (16).
⚠️ Since Story 20.12b a stranger may hold only 12 of those places and a reader under the rate floor is cut; the verdict below predates that and was not re-run.
An honest peer on a fifth address then asks for a stream.

NETWORK: Story 20.7's address mode (`addr_net.py up`). The stream cap is keyed by source address (an IPv4 address or an IPv6 /64), loopback is exempt,
so this script REFUSES a loopback victim. The four hostile addresses are four addresses of ONE /16 (`addr_net.hostile_addresses`), not four /16s: the
cap is per address, so four addresses suffice; a per-range cap, if one existed, is not exercised by this script (stated, not hidden).

  python3 testnet/scripts/stream_drip.py --variant attack          period 59 s: the honest probe, late in the hold, must still be served
  python3 testnet/scripts/stream_drip.py --variant control         period 75 s (past the idle limit): the node must evict the streams; the SAME probe
                                                                   is then served. The control is the attack's effect switched off: it shows the
                                                                   probe can read "served" only because the places were free, so an attack-run
                                                                   "served" is the defence working, and a "refused" in the attack run is the pin.
  ... --then-restart                                               after the run the victim restarts and the whole judgement is repeated

`[CANDIDATE]`; nothing clears I-9.
"""
from __future__ import annotations

import argparse
import json
import subprocess
import sys
import time
from pathlib import Path

SCRIPTS = Path(__file__).resolve().parent
sys.path.insert(0, str(SCRIPTS))
import addr_net as AN  # noqa: E402
import hostile_remaining as HR  # noqa: E402

MAX_CONCURRENT_STREAMS = 16
MAX_STREAMS_PER_ADDRESS = 4
STREAM_IDLE_LIMIT_S = 60
SCOPE = "One machine, 10 containers, four hostile addresses in one /16 (the stream cap is per address); one operator."


def stream_drip_verdict(variant: str, opened_total: int, baseline_probe_ok: bool, late_probe_ok: bool, streams_still_held: int,
                        own_address_probe_ok: bool | None = None, max_streams: int = MAX_CONCURRENT_STREAMS) -> dict:
    """PURE. The NODE's stream table is read through `own_address_probe_ok`: a probe from the DRIPPING address itself, taken while the drip is in hand. The client's
    own count of "held" streams is not evidence (the client buffers items): it is recorded, never judged (DW-1484).
      attack: pass iff the own-address probe was REFUSED (the node's table really holds the address's places: the effect exists) AND the honest probe from
              another address was served; fail iff the honest probe from another address was refused; invalid if the own-address probe was served (the
              drip held nothing: there was no effect to defend against) or not measured.
      control (75 s, past the idle limit): pass iff the own-address probe was SERVED (the effect is off: the node evicted the streams) and the honest probe was
              served; an own-address probe still refused reads INVALID (the control did not switch the effect off).
      invalid: not every stream place was asked for, or the baseline probe was refused."""
    reasons = []
    if opened_total < max_streams:
        reasons.append(f"only {opened_total} of {max_streams} stream places were taken: the attack never asked for every place")
    if not baseline_probe_ok:
        reasons.append("the honest probe was refused BEFORE the attack: it measures nothing")
    if own_address_probe_ok is None:
        reasons.append("the own-address probe was not measured: the node's stream table was never read")
    if reasons:
        return {"verdict": "invalid", "reasons": reasons}
    if variant == "attack":
        if not late_probe_ok:
            return {"verdict": "fail", "reasons": [f"the honest probe was refused while the drip held its places ({streams_still_held} of {opened_total} streams still held by the client's count)"]}
        if own_address_probe_ok:
            return {"verdict": "invalid", "reasons": ["the own-address probe was served: the 59 s drip did not hold the node's per-address table, so there is no effect for the honest probe to survive"]}
        return {"verdict": "pass", "reasons": ["the own-address probe was refused (the node's table holds the dripping address's places) and the honest probe from another address was served"]}
    if not own_address_probe_ok:
        return {"verdict": "invalid", "reasons": ["control: the own-address probe was still refused past the idle limit: the effect was not switched off"]}
    if not late_probe_ok:
        return {"verdict": "fail", "reasons": ["control: the streams were evicted (the own-address probe was served) and the honest probe was STILL refused"]}
    return {"verdict": "pass", "reasons": ["control: the node evicted the idle streams (the own-address probe was served) and the honest probe was served"]}


def probe(h0: dict, victim: dict) -> dict:
    sub = ["stream-probe", "--tries", "1"]
    r = AN.run(["docker", *AN.hostile_docker_args(h0, f"{AN.PREFIX}honest"), *AN.tool_argv(victim, h0, sub)], check=False, timeout=120)
    try:
        AN.rm_container(f"{AN.PREFIX}honest")
    except AN.Fail:
        pass
    if r.returncode != 0:
        return {"opened": False, "error": f"tool exit {r.returncode}: {r.stderr[-300:]}"}
    res = AN.parse_tool_json(r.stdout).get("results") or []
    return res[0] if res else {"opened": False, "error": "tool printed no results"}


def probe_ok(p: dict) -> bool:
    return bool(p.get("opened")) and bool(p.get("first_item_within_5s"))


def ensure_chain(rec: dict, want: int = 6) -> None:
    """A stream of headers needs headers: an empty chain ends every stream empty and no probe reads anything (the first live run, INVALID)."""
    tip = AN.http_tip(rec["node"][-1]["v4"]) or {}
    if tip.get("height", 0) < want:
        AN.mine(rec["node"][0], want - tip.get("height", 0))
        end = time.time() + 60
        while (AN.http_tip(rec["node"][-1]["v4"]) or {}).get("height", 0) < want and time.time() < end:
            time.sleep(1)


def one_run(rec: dict, variant: str, hold_s: int, chain: int = 6) -> dict:
    ensure_chain(rec, chain)
    victim = rec["node"][-1]
    hs = AN.hostile_addresses(MAX_CONCURRENT_STREAMS // MAX_STREAMS_PER_ADDRESS)
    h0 = AN.honest_address()
    period = 59 if variant == "attack" else 75
    baseline = probe(h0, victim)
    procs, opened_total, late, dones = [], 0, None, []
    try:
        for h in hs:
            sub = ["stream-drip", "--streams", str(MAX_STREAMS_PER_ADDRESS), "--period-secs", str(period), "--hold-secs", str(hold_s)]
            procs.append(subprocess.Popen(["docker", *AN.hostile_docker_args(h, h["name"]), *AN.tool_argv(victim, h, sub)], stdout=subprocess.PIPE, stderr=subprocess.DEVNULL, text=True))
        first = []
        for p in procs:
            line = AN.read_line(p, 90)
            if not line.strip():
                raise AN.Fail("a hostile container printed no JSON line within 90 s")
            first.append(json.loads(line))
        opened_total = sum(f["streams_opened"] for f in first)
        t0 = time.monotonic()
        # the probe goes in late: after two reads of the drip (118 s at 59 s) and well past the idle limit, but before the hold ends
        wait = max(0.0, min(hold_s - 20, 2 * period - 1 + 10) - (time.monotonic() - t0))
        time.sleep(wait)
        late = probe(h0, victim)
        for p in procs:
            line = AN.read_line(p, hold_s + 60)
            dones.append(json.loads(line) if line.strip() else {})
    finally:
        for p in procs:
            if p.poll() is None:
                p.kill()
        time.sleep(2)      # `--rm` containers are already being removed
        for h in hs:
            try:
                AN.rm_container(h["name"])
            except AN.Fail:
                pass
    held = sum(d.get("streams_still_held", 0) for d in dones)
    # "still held" is read at the END of the hold; a stream the node ended before the probe time would not have shown at probe time either
    own = [d.get("own_address_probe") for d in dones if d.get("own_address_probe") is not None]
    own_ok = None if (not own or len(own) < len(dones) or any(o.get("unmeasured") for o in own)) else all(probe_ok(o) for o in own)     # any refused probe from a dripping address is the node's word that the table is held
    v = stream_drip_verdict(variant, opened_total, probe_ok(baseline), probe_ok(late or {}), held, own_ok)
    return {"variant": variant, "period_s": period, "hold_s": hold_s, "streams_opened_total": opened_total, "baseline_probe": baseline, "late_probe": late,
            "own_address_probes": own, "drip_reports": dones, "first_lines": first, **v}


WORD = {"pass": "pass", "fail": "fail", "invalid": "invalid"}


def main() -> int:
    ap = argparse.ArgumentParser(description=__doc__, formatter_class=argparse.RawDescriptionHelpFormatter)
    ap.add_argument("--variant", choices=["attack", "control"], default="attack")
    ap.add_argument("--hold-s", type=int, default=150)
    ap.add_argument("--chain", type=int, default=6, help="mine the chain up to this height first: a stream holds its place only while the node has items left to send, so a chain "
                    "shorter than the transport's buffers ends every stream at once (the first live run: the drip held nothing at the node)")
    ap.add_argument("--then-restart", action="store_true")
    ap.add_argument("--out")
    a = ap.parse_args()
    if a.variant != "control" and a.hold_s < 2 * 59 + 20:
        ap.error("--hold-s must be at least 138 for the attack: the late probe must follow two reads of the drip")
    rec = AN.read_record()
    victim = rec["node"][-1]
    if AN.ipaddress.ip_address(victim["v4"]).is_loopback or not victim.get("name", "").startswith("agc-addr-"):
        print("stream_drip: the victim is loopback or not an agc-addr container: the stream cap is address-keyed and loopback is exempt (Story 20.7): refusing", file=sys.stderr)
        return 2
    name = f"stream-drip-{a.variant}" + ("-then-restart" if a.then_restart else "")
    result = {"leg": name, "scope": SCOPE, "started": time.strftime("%Y-%m-%d %H:%M:%S %z")}
    try:
        result["run"] = first = one_run(rec, a.variant, a.hold_s, a.chain)
        word = first["verdict"]
        if a.then_restart:
            subprocess.run(["docker", "restart", victim["name"]], check=True, timeout=120)
            end = time.time() + 120
            while AN.http_tip(victim["v4"]) is None and time.time() < end:
                time.sleep(1)
            if AN.http_tip(victim["v4"]) is None:
                result["after_restart"] = {"verdict": "invalid", "reasons": ["the victim did not answer after the restart"]}
            else:
                result["after_restart"] = one_run(rec, a.variant, a.hold_s, a.chain)
            result["restart"] = HR.restart_record({"pass": "pass", "fail": "fail"}.get(first["verdict"], "invalid"), {"pass": "pass", "fail": "fail"}.get(result["after_restart"]["verdict"], "invalid"))
            if result["after_restart"]["verdict"] == "invalid" and word == "pass":
                word = "invalid"
            elif result["after_restart"]["verdict"] == "fail":
                word = "fail"
        code = {"pass": 0, "fail": 1, "invalid": 2}[word]
    except (AN.Fail, subprocess.SubprocessError, OSError, ValueError, KeyError) as e:
        result["leg_error"] = f"{type(e).__name__}: {e}"[:400]
        code = 2
    out = Path(a.out) if a.out else AN.REPO / "testnet" / "results" / "story-20-9" / f"{name}.json"
    out.parent.mkdir(parents=True, exist_ok=True)
    out.write_text(json.dumps(result, indent=2, default=str) + "\n")
    AN.say(f"{name}: exit {code}; wrote {out}")
    return code


if __name__ == "__main__":
    sys.exit(main())
