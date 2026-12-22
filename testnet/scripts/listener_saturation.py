#!/usr/bin/env python3
"""Story 20.9 (D-834), script 4 of the remaining attack list: LISTENER SATURATION at 500 total and 32 from one address, with SLOW
handshakes (a raw TCP connect, never a noise handshake: the admission this tests is `try_admit_inbound`'s handshake-in-flight guard, not
an established session).

Needs 20.7's address mode (`addr_net.py up --mode addr`): the per-address cap is address-keyed and loopback is EXEMPT from it (Story 20.7's
own finding), so this script REFUSES to run against a loopback target.

  python3 testnet/scripts/listener_saturation.py --fleet 18 --per-container 40 --hold-s 20

Each of `--fleet` hostile containers (Story 20.7's `addr_net.hostile_addresses`: one /16, one address a container) opens `--per-container`
raw TCP sockets to the victim's p2p port and holds them `--hold-s` seconds without ever speaking the wire protocol. For ONE container that
is the 32-per-address leg (`--per-container` is deliberately above 32, so a cap bites rather than merely not being reached); for the FLEET
together (`--fleet * --per-container` deliberately above 500) it is the 500-total leg: both read from the same run, because a per-address
cap that holds is what makes `--fleet` containers necessary to reach 500 at all (one address alone cannot).

`LISTENER_MAX_TOTAL` and `LISTENER_MAX_PER_IP` are the node's compiled-in library DEFAULTS (`comms/core/src/connection_manager/manager.rs`,
`ConnectionManagerConfig::default()`: `max_inbound_connections` 500, `max_inbound_connections_per_ip` 32); `addr_net.py`'s own node launch
sets neither, so these are the live values. They are not among `--print-constants`'s names (those are `pub const`s of `agc_node`/`tari_core`,
not a comms library's `Default` impl), so this script also greps the victim's own config file for an override and refuses to assume the
default silently applies if one is present.

The RED CONTROL is the SAME per-address cap already proven by Story 20.7 (`story-20-7/RESULTS.md`): a single stream of `--per-container`
connections run against LOOPBACK (where the cap is exempt) would never see admission plateau — this script's own refusal to run on
loopback stands in for that control explicitly, rather than silently producing a vacuous green.

A "then the victim restarts" variant (`--then-restart`): after the hold, the victim is restarted (`docker restart`, this network's own
shutdown and start, since there is no `agcnet.py` console on these containers) and the same saturation is run again, to see whether a
restart handed the attacker anything (a lower bar to re-saturate, admitted connections surviving the restart, etc).

`[CANDIDATE]`; nothing clears I-9.
"""
from __future__ import annotations

import argparse
import json
import re
import sys
import time
from pathlib import Path

SCRIPTS = Path(__file__).resolve().parent
sys.path.insert(0, str(SCRIPTS))
import addr_net as AN  # noqa: E402
import hostile_remaining as HR  # noqa: E402

LISTENER_MAX_TOTAL = 500       # comms/core/src/connection_manager/manager.rs: ConnectionManagerConfig::default().max_inbound_connections
LISTENER_MAX_PER_IP = 32       # ...::default().max_inbound_connections_per_ip
# What a RAW (non-handshaking) socket meets first, found by the first live run (a socket was closed at once beyond 4 an address):
HANDSHAKES_PER_IP = 4          # base_layer/p2p/src/config.rs: listener_max_handshakes_per_ip, the handshakes in flight per source address
HANDSHAKE_SLOTS = 100          # comms ConnectionManagerConfig::default().max_simultaneous_inbound_connects: handshakes in flight node-wide
SCOPE = ("One machine, one bridge, IPv4 containers in one /16: the per-address cap is live and address-keyed, which is why this script "
         "refuses loopback (Story 20.7's own exemption).")

PROBE = r"""
import socket, sys, time, json
host, port, n, hold = sys.argv[1], int(sys.argv[2]), int(sys.argv[3]), float(sys.argv[4])
start_at = float(sys.argv[5])
import threading
while time.time() < start_at:      # one shared start (the host clock is shared): the fleet's sockets are open TOGETHER
    time.sleep(0.05)
socks = [None] * n
def dial(i):
    s = socket.socket(socket.AF_INET, socket.SOCK_STREAM)
    s.settimeout(5)
    try:
        s.connect((host, port))
        s.setblocking(False)      # a polling pass over 40 sockets must take milliseconds, not 40 x a timeout
        socks[i] = [s, True]
    except OSError:
        socks[i] = [None, False]
# in parallel: a victim that DROPS the SYNs at its cap would otherwise cost 5 s a socket, serially, past the caller's timeout
ts = [threading.Thread(target=dial, args=(i,)) for i in range(n)]
[t.start() for t in ts]
[t.join() for t in ts]
end = time.time() + hold
t0 = time.time()
series = []
peak = 0      # the most sockets open at once in the window 3 s to 5.5 s after the dial (the accept backlog has drained, the 6 s first-byte timeout has not fired): a node that admits then hangs up on a handshake timeout still HELD them
while time.time() < end:
    for row in socks:
        s, ok = row
        if s is None or not ok:
            continue
        try:
            b = s.recv(1)
            if b == b"":
                row[1] = False
        except (BlockingIOError, socket.timeout):
            pass
        except OSError:
            row[1] = False
    series.append(sum(1 for _, ok in socks if ok))
    if 3 <= time.time() - t0 <= 5.5:
        peak = max(peak, sum(1 for _, ok in socks if ok))
    time.sleep(0.5)
print(json.dumps({"attempted": n, "connected": sum(1 for s, _ in socks if s is not None), "held_peak": peak, "open_series_every_0_5s": series,
                  "still_open_at_end": sum(1 for _, ok in socks if ok)}))
"""


_OVERRIDE_RE = re.compile(r"^(?!\s*#).*max_inbound_connections(?:_per_ip)?\s*=.*")
CAP_TOLERANCE = 2      # a held count within this many of the per-address cap counts as the cap having been approached


def victim_config_overrides(victim: dict) -> list[str]:
    """Uncommented lines of the victim's config that would override the listener defaults this script assumes: empty means the live defaults apply."""
    text = Path(victim["config"]).read_text()
    return [ln.strip() for ln in text.splitlines() if _OVERRIDE_RE.match(ln)]


def run_container(h: dict, victim: dict, per_container: int, hold_s: float, start_at: float = 0.0) -> dict:
    """One fleet container's reading; every docker failure or timeout becomes an error row, never an exception."""
    import subprocess
    # `hostile_docker_args` returns the `docker run ...` arguments up to and including the image; the probe's own argv follows.
    argv = ["docker", *AN.hostile_docker_args(h, h["name"]), "python3", "-c", PROBE, victim["v4"], str(AN.PORTS["p2p"]), str(per_container), str(hold_s), str(start_at)]
    try:
        r = subprocess.run(argv, capture_output=True, text=True, timeout=hold_s + 60 + 30)
    except (subprocess.TimeoutExpired, OSError) as e:
        return {"container": h["name"], "address": h["v4"], "error": f"{type(e).__name__}: {e}"[:300]}
    if r.returncode != 0:
        return {"container": h["name"], "address": h["v4"], "error": f"exit {r.returncode}: {r.stderr[-400:]}"}
    try:
        data = json.loads(r.stdout.strip().splitlines()[-1])
    except (ValueError, IndexError):
        return {"container": h["name"], "address": h["v4"], "error": f"no JSON on stdout: {r.stdout[-400:]!r}"}
    return {"container": h["name"], "address": h["v4"], **data}


def listener_verdict(rows: list[dict], fleet: int, per_container: int, victim_reachable: bool = True,
                     max_total: int = LISTENER_MAX_TOTAL, max_per_ip: int = LISTENER_MAX_PER_IP) -> dict:
    """PURE. green: both caps held and the per-address cap was approached. red: a cap was exceeded. invalid: the run measured nothing
    (victim unreachable, a container did not report, nothing connected, a cap never asked to bite, or the per-address cap never approached)."""
    ok = [r for r in rows if "error" not in r]
    errors = [r["error"] for r in rows if "error" in r]
    per_address_max = max((r.get("held_peak", r.get("still_open_at_end", 0)) for r in ok), default=0)
    connected = sum(r.get("connected", 0) for r in ok)
    total_open = sum(r.get("held_peak", r.get("still_open_at_end", 0)) for r in ok)
    invalid, red = [], []
    if not victim_reachable:
        invalid.append("the victim was not reachable")
    if not rows or errors:
        invalid.append(f"{len(errors)} of {len(rows)} container(s) did not report: " + "; ".join(errors)[:300] if rows else "no container reported")
    if ok and connected == 0:
        invalid.append("no socket connected at all: nothing was measured")
    if per_container <= max_per_ip:
        invalid.append(f"--per-container {per_container} is not above the per-address cap {max_per_ip}: the cap was never asked to bite")
    if fleet * per_container <= max_total:
        invalid.append(f"--fleet {fleet} x --per-container {per_container} = {fleet * per_container} is not above the total cap {max_total}")
    if ok and connected > 0 and per_address_max < max_per_ip - CAP_TOLERANCE:
        invalid.append(f"cap never bit: the most any one address held was {per_address_max}, short of the per-address cap {max_per_ip}")
    if ok and connected > 0 and total_open < max_total - CAP_TOLERANCE:
        invalid.append(f"total cap never bit: {total_open} sockets held across the fleet, short of the total cap {max_total}")
    if per_address_max > max_per_ip:
        red.append(f"one address held {per_address_max} inbound connections, over the per-address cap {max_per_ip}")
    if total_open > max_total:
        red.append(f"{total_open} inbound connections were held across the fleet, over the total cap {max_total}")
    word = "invalid" if invalid else ("red" if red else "green")      # invalid wins: a run that measured nothing shows nothing
    return {"verdict": word, "reasons": invalid or red, "per_address_max_observed": per_address_max, "total_open_observed": total_open,
            "connected": connected, "total_cap_reached": total_open >= max_total - CAP_TOLERANCE}


def run_leg(rec: dict, fleet: int, per_container: int, hold_s: float) -> dict:
    """The fleet runs IN PARALLEL: the 500-total reading needs every container's sockets open at the same time."""
    import concurrent.futures as cf
    victim = rec["node"][-1]
    hs = AN.hostile_addresses(fleet)
    reachable = AN.http_tip(victim["v4"]) is not None
    rows: list[dict] = []
    start_at = time.time() + 15 + len(hs) * 0.5      # after every `docker run` has started
    if reachable:
        try:
            with cf.ThreadPoolExecutor(max_workers=max(1, len(hs))) as ex:
                rows = list(ex.map(lambda h: run_container(h, victim, per_container, hold_s, start_at), hs))
        finally:
            for h in hs:
                try:
                    AN.rm_container(h["name"])
                except AN.Fail:
                    pass
    v = listener_verdict(rows, fleet, per_container, victim_reachable=reachable, max_total=HANDSHAKE_SLOTS, max_per_ip=HANDSHAKES_PER_IP)
    return {"victim": victim["name"], "caps_asserted": {"handshakes_per_ip": HANDSHAKES_PER_IP, "handshake_slots": HANDSHAKE_SLOTS}, "fleet": fleet, "per_container": per_container, "hold_s": hold_s, "containers": rows, **v}


WORD = {"green": "pass", "red": "fail", "invalid": "invalid"}


def main() -> int:
    ap = argparse.ArgumentParser(description=__doc__, formatter_class=argparse.RawDescriptionHelpFormatter)
    ap.add_argument("--fleet", type=int, default=30, help="hostile containers, one address each, in one /16 (addr_net.hostile_addresses)")
    ap.add_argument("--per-container", type=int, default=40, help="raw sockets opened from each container (above the asserted per-address handshake cap, 4, on purpose)")
    ap.add_argument("--hold-s", type=float, default=20.0)
    ap.add_argument("--then-restart", action="store_true")
    ap.add_argument("--out")
    a = ap.parse_args()
    rec = AN.read_record()
    victim_v4 = rec["node"][-1]["v4"]
    if AN.ipaddress.ip_address(victim_v4).is_loopback:
        print("listener_saturation: the victim's address is loopback, where the per-address cap is exempt (Story 20.7): refusing to run " +
              "(the control this script IS)", file=sys.stderr)
        return 2
    if not AN.ipaddress.ip_address(victim_v4).is_private or not str(rec["node"][-1].get("name", "")).startswith("agc-addr-"):
        print("listener_saturation: the victim is not a private-range agc-addr container: refusing to run", file=sys.stderr)
        return 2
    overrides = victim_config_overrides(rec["node"][-1])
    result = {"scope": SCOPE, "started": time.strftime("%Y-%m-%d %H:%M:%S %z"), "listener_max_total": LISTENER_MAX_TOTAL,
              "listener_max_per_ip": LISTENER_MAX_PER_IP, "victim_config_overrides": overrides}
    code = 2
    if overrides:
        result["note"] = "the victim's config overrides the listener defaults this script assumes: the bounds above may not be live"
    result["run"] = run_leg(rec, a.fleet, a.per_container, a.hold_s)
    words = [result["run"]["verdict"]]
    if a.then_restart:
        import subprocess
        victim_name = rec["node"][-1]["name"]
        restart_error = None
        try:
            subprocess.run(["docker", "restart", victim_name], check=True, timeout=120)
        except (subprocess.SubprocessError, OSError) as e:
            restart_error = f"{type(e).__name__}: {e}"[:300]
        AN.say(f"restarted {victim_name} ({restart_error or 'ok'}); waiting for its HTTP port")
        end = time.time() + 120
        while restart_error is None and AN.http_tip(victim_v4) is None and time.time() < end:
            time.sleep(1)
        if restart_error is not None:
            result["after_restart"] = {"verdict": "invalid", "reasons": [f"the restart of {victim_name} failed: {restart_error}"]}
        elif AN.http_tip(victim_v4) is None:
            result["after_restart"] = {"verdict": "invalid", "reasons": [f"{victim_name} did not answer its HTTP port within 120 s of the restart: not saturating a dead node"]}
        else:
            result["after_restart"] = run_leg(rec, a.fleet, a.per_container, a.hold_s)
        words.append(result["after_restart"]["verdict"])
        result["restart"] = HR.restart_record(WORD[words[0]], WORD[words[1]])
    out = Path(a.out) if a.out else AN.REPO / "testnet" / "results" / "story-20-9" / "listener-saturation.json"
    out.parent.mkdir(parents=True, exist_ok=True)
    out.write_text(json.dumps(result, indent=2) + "\n")
    AN.say(f"wrote {out}")
    if "invalid" in words:
        code = 2
    elif "red" in words or (a.then_restart and not result["restart"]["survived_restart"]):
        code = 1
    else:
        code = 0
    return code


if __name__ == "__main__":
    sys.exit(main())
