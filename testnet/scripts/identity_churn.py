#!/usr/bin/env python3
"""Story 20.9 (D-834), script 6: IDENTITY CHURN against the victim's sessions and streams (and its log of bans), COMPRESSED.

NETWORK: Story 20.7's address mode (`addr_net.py up`); refuses a loopback victim (per-address defences are exempt there).

Each CYCLE two hostile addresses (Story 20.22b: three) each open 4 streams from 4 FRESH identities (`agc_hostile_peer stream-drip --period-secs 1 --hold-secs 3`), read a few items
fast and go away; an honest probe (`stream-probe`, from its own address) is made in the middle of every cycle. Per cycle: 8 new identities and 8 sessions (12 and 12 with three addresses).

COMPRESSION, stated: the benchmark asks for HOURS of churn. This runs `--minutes` (default 4) at the SAME per-hour rate (`ids_per_hour` in the result is
computed from the run, not assumed), with the node's clocks unchanged. It therefore shows the node's behaviour under that rate over minutes. It does NOT
show anything that needs hours to appear: ban or standing expiry, a peer table that fills over a day, slow memory growth, a DB that grows. Those need the
real-length run (Story 20.22). The gate and the push slots are NOT churned here (they need Story 20.8's loopback network, which has no addresses): the
churn is against sessions, streams and the honest peer's service, plus the victim's own count of ban lines in its log and its memory.

  python3 testnet/scripts/identity_churn.py                      the run: every honest probe must be served; the victim's memory must not grow past a bound
  python3 testnet/scripts/identity_churn.py --variant control    RED CONTROL: the victim is PAUSED (`docker pause`) for the run, so every probe is refused: the verdict must read FAIL
  ... --then-restart                                             the victim restarts, and the same churn and judgement run again

`[CANDIDATE]`; nothing clears I-9.
"""
from __future__ import annotations

import argparse
import json
import re
import subprocess
import sys
import time
from pathlib import Path

SCRIPTS = Path(__file__).resolve().parent
sys.path.insert(0, str(SCRIPTS))
import addr_net as AN  # noqa: E402
import hostile_remaining as HR  # noqa: E402
import stream_drip as SD  # noqa: E402

MIN_PROBES = 10
SERVED_FLOOR = 0.95          # the share of honest probes that must be served
MEM_GROWTH_LIMIT_MB = 150    # `[ESTIMATE]`: growth of the victim's memory over a compressed run that would be a leak worth a story


def churn_verdict(variant: str, probes_ok: int, probes_total: int, ids_opened: int, mem_before_mb: float | None, mem_after_mb: float | None) -> dict:
    """PURE. invalid: too few probes, or no identity ever got a stream (nothing churned). fail: the honest peer was served less than SERVED_FLOOR of the time,
    or the victim's memory grew past the bound. pass otherwise. The control (a paused victim) is expected to read FAIL; a control that reads pass is
    reported as INVALID (the judge cannot read red)."""
    reasons = []
    need = 3 if variant == "control" else MIN_PROBES      # a paused victim makes every probe wait out its timeout: few probes fit in a run
    if probes_total < need:
        reasons.append(f"only {probes_total} probes were made (need {need})")
    if variant != "control" and (mem_before_mb is None or mem_after_mb is None):
        reasons.append("the victim's memory could not be read: the growth bound was not judged")
    if variant != "control" and ids_opened == 0:
        reasons.append("no hostile identity opened a stream: nothing churned")
    if reasons:
        return {"verdict": "invalid", "reasons": reasons}
    share = probes_ok / probes_total
    bad = []
    if share < SERVED_FLOOR:
        bad.append(f"the honest peer was served in {probes_ok} of {probes_total} probes ({share:.0%}), below {SERVED_FLOOR:.0%}")
    if mem_before_mb is not None and mem_after_mb is not None and mem_after_mb - mem_before_mb > MEM_GROWTH_LIMIT_MB:
        bad.append(f"the victim's memory grew {mem_after_mb - mem_before_mb:.0f} MB, past {MEM_GROWTH_LIMIT_MB} MB")
    if variant == "control":
        if bad:
            return {"verdict": "pass", "reasons": ["control read RED as it must: " + "; ".join(bad)]}
        return {"verdict": "invalid", "reasons": ["control: the paused victim still read green: the judge cannot read red"]}
    return {"verdict": "fail", "reasons": bad} if bad else {"verdict": "pass", "reasons": [f"{probes_ok} of {probes_total} honest probes served"]}


def mem_mb(name: str) -> float | None:
    r = subprocess.run(["docker", "stats", "--no-stream", "--format", "{{.MemUsage}}", name], capture_output=True, text=True, timeout=60)
    try:
        used = r.stdout.split("/")[0].strip()
        for unit, mul in (("GiB", 1024.0), ("MiB", 1.0), ("KiB", 1 / 1024), ("kB", 1 / 1024), ("MB", 1.0), ("GB", 1024.0), ("B", 1 / 1048576)):
            if used.endswith(unit):
                return float(used[: -len(unit)]) * mul
    except ValueError:
        pass
    return None


def ban_lines(name: str, since: str) -> int:
    r = subprocess.run(["docker", "logs", "--since", since, name], capture_output=True, text=True, timeout=60)
    return sum(1 for ln in (r.stdout + r.stderr).splitlines() if re.search(r"\bban(ned|s)?\b", ln, re.I))


def one_run(rec: dict, variant: str, minutes: float, addresses: int = 2) -> dict:
    SD.ensure_chain(rec)
    victim = rec["node"][-1]
    hs = AN.hostile_addresses(addresses)      # 2 for script 6 as first run; Story 20.22b asks 3
    h0 = AN.honest_address()
    started = time.strftime("%Y-%m-%dT%H:%M:%S")
    mem0 = mem_mb(victim["name"])
    if variant == "control":
        subprocess.run(["docker", "pause", victim["name"]], check=True, timeout=60)
    ok = total = ids = cycles = 0
    probes = []
    end = time.time() + minutes * 60
    t0 = time.time()
    try:
        while time.time() < end:
            cycles += 1
            procs = [subprocess.Popen(["docker", *AN.hostile_docker_args(h, h["name"]), *AN.tool_argv(victim, h, ["stream-drip", "--streams", "4", "--period-secs", "1", "--hold-secs", "3"])],
                                      stdout=subprocess.PIPE, stderr=subprocess.DEVNULL, text=True) for h in hs]
            time.sleep(1.5)
            p = SD.probe(h0, victim)
            total += 1
            ok += 1 if SD.probe_ok(p) else 0
            probes.append(SD.probe_ok(p))
            for pr in procs:
                line = AN.read_line(pr, 30)         # the first line: how many streams opened
                try:
                    ids += json.loads(line)["streams_opened"] if line.strip() else 0
                except (ValueError, KeyError):
                    pass
                try:
                    pr.wait(timeout=30)
                except subprocess.TimeoutExpired:
                    pr.kill()
            time.sleep(1)
    finally:
        if variant == "control":
            subprocess.run(["docker", "unpause", victim["name"]], check=False, timeout=60)
        time.sleep(2)
        for h in hs + [h0]:
            try:
                AN.rm_container(h["name"] if "name" in h else f"{AN.PREFIX}honest")
            except AN.Fail:
                pass
        try:
            AN.rm_container(f"{AN.PREFIX}honest")
        except AN.Fail:
            pass
    elapsed = time.time() - t0
    mem1 = mem_mb(victim["name"])
    v = churn_verdict(variant, ok, total, ids, mem0, mem1)
    return {"variant": variant, "cycles": cycles, "elapsed_s": round(elapsed), "identities_opened_streams": ids, "ids_per_hour": round(ids * 3600 / elapsed) if elapsed else 0,
            "probes_ok": ok, "probes_total": total, "probe_series": probes, "victim_mem_mb_before": mem0, "victim_mem_mb_after": mem1,
            "ban_lines_in_victim_log": ban_lines(victim["name"], started), "compression": "minutes of churn at the stated per-hour rate; nothing that needs hours is shown", **v}


def main() -> int:
    ap = argparse.ArgumentParser(description=__doc__, formatter_class=argparse.RawDescriptionHelpFormatter)
    ap.add_argument("--variant", choices=["churn", "control"], default="churn")
    ap.add_argument("--minutes", type=float, default=4)
    ap.add_argument("--then-restart", action="store_true")
    ap.add_argument("--out")
    a = ap.parse_args()
    rec = AN.read_record()
    victim = rec["node"][-1]
    if AN.ipaddress.ip_address(victim["v4"]).is_loopback or not victim.get("name", "").startswith("agc-addr-"):
        print("identity_churn: the victim is loopback or not an agc-addr container: refusing (per-address defences are exempt on loopback)", file=sys.stderr)
        return 2
    variant = "control" if a.variant == "control" else "churn"
    name = f"identity-churn-{a.variant}" + ("-then-restart" if a.then_restart else "")
    result = {"leg": name, "started": time.strftime("%Y-%m-%d %H:%M:%S %z")}
    try:
        result["run"] = first = one_run(rec, variant, a.minutes)
        word = first["verdict"]
        if a.then_restart:
            subprocess.run(["docker", "restart", victim["name"]], check=True, timeout=120)
            end = time.time() + 120
            while AN.http_tip(victim["v4"]) is None and time.time() < end:
                time.sleep(1)
            result["after_restart"] = one_run(rec, variant, a.minutes) if AN.http_tip(victim["v4"]) else {"verdict": "invalid", "reasons": ["the victim did not answer after the restart"]}
            result["restart"] = HR.restart_record({"pass": "pass", "fail": "fail"}.get(word, "invalid"), {"pass": "pass", "fail": "fail"}.get(result["after_restart"]["verdict"], "invalid"))
            if result["after_restart"]["verdict"] == "fail":
                word = "fail"
            elif word == "pass" and result["after_restart"]["verdict"] != "pass":
                word = result["after_restart"]["verdict"]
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
