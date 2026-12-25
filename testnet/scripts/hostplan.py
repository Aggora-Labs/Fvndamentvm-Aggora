#!/usr/bin/env python3
"""Story 4.8 T2: the two-host plan. Standard library only. Used by up.sh (`hostplan.py derive FILE`), by agcnet.Net (tunnels) and by the clock-offset probe.

The plan is JSON (up.sh already needs `jq`):

    {"profile": "HOME",                       # LAN | HOME | FAR | THIN (link_shaper.PROFILES), the shaper every node sits behind
     "monerod_host": "main",                  # the host that runs the regtest monerod; it must be the host up.sh runs on (`local`)
     "hosts": [
       {"name": "main", "lan": "192.0.2.24", "local": true, "base_port": 28100, "nodes": [0, 1, 2, 3, 4]},
       {"name": "server", "lan": "192.0.2.32", "ssh": "server", "repo": ".",
        "run": "./testnet/run", "base_port": 28100, "nodes": [5, 6, 7, 8, 9]}]}

Nodes are numbered globally 0..N-1 and each belongs to exactly one host. Node i of a host with base port B listens, per the port plan of lib.sh:
    B + 100 + 10 i        the SHAPER, on the host's LAN address: the node's advertised p2p address (what a peer on the other host dials)
    B + 100 + 10 i + 1    gRPC, 127.0.0.1 only
    B + 100 + 10 i + 2    the HTTP query service, 127.0.0.1 only
    B + 100 + 10 i + 3    the node's REAL p2p listener, 127.0.0.1 only, behind the shaper
Only p2p crosses the LAN. A harness on the local host reaches a remote node's gRPC and HTTP through `ssh -L` tunnels (`tunnel_specs`).
"""
from __future__ import annotations

import json
import os
import re
import statistics
import sys
from typing import Dict, List, Optional, Sequence, Tuple

PROFILE_NAMES = ("LAN", "HOME", "FAR", "THIN")        # link_shaper.PROFILES (a test keeps the two in step)
OFFSET_SHAPER, OFFSET_GRPC, OFFSET_HTTP, OFFSET_REAL_P2P = 0, 1, 2, 3
MAX_NODES = 12                                         # lib.sh carries 12 miner addresses
TUNNEL_BASE_DEFAULT = 30100                            # local end of a tunnel: TUNNEL_BASE + 2 i (gRPC) and + 1 (HTTP), node i. DW-1036: below 32768 (the kernel ephemeral range starts there); node ports are 28100 + 30 i + 0..3, so 12 nodes end at 28463 and the tunnels at 30124
NAME_RE = re.compile(r"^[A-Za-z0-9_.-]+$")
LAN_RE = re.compile(r"^\d{1,3}(\.\d{1,3}){3}$")
PATH_RE = re.compile(r"^[A-Za-z0-9_./+@%:,~-]+$")      # the same plain-path rule up.sh applies to RUN and REPO


class PlanError(ValueError):
    """The plan is wrong; the message names the host, node or field."""


def load_plan(path: str) -> dict:
    try:
        with open(path) as fh:
            return json.load(fh)
    except OSError as e:
        raise PlanError(f"cannot read host plan {path}: {e}") from e
    except ValueError as e:
        raise PlanError(f"host plan {path} is not JSON: {e}") from e


def derive(plan: dict) -> dict:
    """Validate and expand. Refuses, by name: an unknown profile, a node on two hosts or on none, a gap in the numbering, a port used twice on one
    host (two nodes, or a node and monerod), a monerod host that is not the local one, two local hosts, a remote host with no `ssh` or `repo`."""
    if not isinstance(plan, dict):
        raise PlanError("the plan must be a JSON object")
    profile = str(plan.get("profile", "LAN")).upper()
    if profile not in PROFILE_NAMES:
        raise PlanError(f"profile {plan.get('profile')!r}: one of {', '.join(PROFILE_NAMES)}")
    hosts = plan.get("hosts")
    if not isinstance(hosts, list) or len(hosts) < 1:
        raise PlanError("the plan names no hosts")
    names, owner = set(), {}
    out_hosts: List[dict] = []
    locals_ = [h for h in hosts if isinstance(h, dict) and h.get("local")]
    if len(locals_) != 1:
        raise PlanError(f"exactly one host must be `local` (the one up.sh runs on), found {len(locals_)}")
    for h in hosts:
        if not isinstance(h, dict):
            raise PlanError("a host entry must be an object")
        name = h.get("name")
        if not isinstance(name, str) or not NAME_RE.match(name):
            raise PlanError(f"host name {name!r}: letters, digits, _ . - only")
        if name in names:
            raise PlanError(f"host {name!r} is named twice")
        names.add(name)
        lan = h.get("lan")
        if not isinstance(lan, str) or not LAN_RE.match(lan) or any(int(x) > 255 for x in lan.split(".")):
            raise PlanError(f"host {name}: `lan` must be an IPv4 address, got {lan!r}")
        base = h.get("base_port", 28100)
        if not isinstance(base, int) or not 1024 <= base <= 65535:
            raise PlanError(f"host {name}: base_port {base!r} is not a port from 1024")
        nodes = h.get("nodes", [])
        if not isinstance(nodes, list) or not all(isinstance(n, int) and n >= 0 for n in nodes):
            raise PlanError(f"host {name}: `nodes` must be a list of node numbers")
        is_local = bool(h.get("local"))
        if not is_local:
            if not h.get("ssh") or not isinstance(h.get("ssh"), str):
                raise PlanError(f"host {name}: a remote host needs `ssh` (the name `ssh` takes)")
            if not h.get("repo") or not PATH_RE.match(str(h["repo"])):
                raise PlanError(f"host {name}: a remote host needs `repo` (a plain path to its clone)")
        for key in ("repo", "run"):
            if h.get(key) is not None and not PATH_RE.match(str(h[key])):
                raise PlanError(f"host {name}: `{key}` {h[key]!r} has a character that needs quoting; use a plain path")
        for n in nodes:
            if n in owner:
                raise PlanError(f"node {n} is on two hosts ({owner[n]} and {name})")
            owner[n] = name
        out_hosts.append({"name": name, "lan": lan, "base_port": base, "nodes": sorted(nodes), "local": is_local,
                          "ssh": h.get("ssh"), "repo": h.get("repo"), "run": h.get("run") or (f"{h['repo']}/testnet/run" if h.get("repo") else None)})
    total = len(owner)
    if total < 1 or sorted(owner) != list(range(total)):
        raise PlanError(f"nodes must be numbered 0..N-1 with no gap and none left out, got {sorted(owner)}")
    if total > MAX_NODES:
        raise PlanError(f"at most {MAX_NODES} nodes (lib.sh carries {MAX_NODES} miner addresses)")
    monerod_host = plan.get("monerod_host", locals_[0]["name"])
    if monerod_host not in names:
        raise PlanError(f"monerod_host {monerod_host!r} is not a host of the plan")
    if monerod_host != locals_[0]["name"]:
        raise PlanError(f"monerod_host {monerod_host!r} is not the local host {locals_[0]['name']!r}: a monerod on a remote host is not supported "
                        "(the harness mines through tunnels from the local host)")
    by_name = {h["name"]: h for h in out_hosts}
    nodes_out: List[dict] = []
    used: Dict[Tuple[str, int], str] = {}
    lan_of = {h['name']: h['lan'] for h in out_hosts}

    def claim(host: str, port: int, what: str) -> None:       # keyed by LAN address: two host entries on one machine share its ports
        if not 1024 <= port <= 65535:
            raise PlanError(f"{what}: port {port} is outside 1024..65535")
        key = (lan_of[host], port)
        if key in used:
            raise PlanError(f"port {port} on {lan_of[host]} (host {host}) is used twice: {used[key]} and {what}")
        used[key] = what

    for h in out_hosts:
        if h["name"] == monerod_host:
            for k in range(3):
                claim(h["name"], h["base_port"] + k, f"monerod (base {h['base_port']} + {k})")
    for i in range(total):
        h = by_name[owner[i]]
        p2p = h["base_port"] + 100 + 10 * i
        for off, what in ((OFFSET_SHAPER, "shaper"), (OFFSET_GRPC, "gRPC"), (OFFSET_HTTP, "http"), (OFFSET_REAL_P2P, "real p2p")):
            claim(h["name"], p2p + off, f"node {i} {what}")
        nodes_out.append({"i": i, "host": h["name"], "lan": h["lan"], "local": h["local"], "p2p": p2p, "grpc": p2p + OFFSET_GRPC,
                          "http_port": p2p + OFFSET_HTTP, "real_p2p": p2p + OFFSET_REAL_P2P,
                          "public": f"/ip4/{h['lan']}/tcp/{p2p}", "listen": f"/ip4/127.0.0.1/tcp/{p2p + OFFSET_REAL_P2P}"})
    return {"profile": profile, "nodes": total, "monerod_host": monerod_host, "local_host": locals_[0]["name"],
            "monerod_base": by_name[monerod_host]["base_port"], "hosts": out_hosts, "node": nodes_out}


# ---- tunnels -----------------------------------------------------------------------------------------------------
def tunnel_base() -> int:
    return int(os.environ.get("AGC_TUNNEL_BASE", TUNNEL_BASE_DEFAULT))


def tunnel_port(node: int, service: str, base: Optional[int] = None) -> int:
    """The LOCAL end of the tunnel to node `node`'s `service` (`grpc` or `http`). Fixed by the node number, so a leg's record names the same port
    twice and two harness runs on one machine collide loudly (ExitOnForwardFailure) rather than reading another run's node."""
    b = tunnel_base() if base is None else base
    if service == "grpc":
        return b + 2 * node
    if service == "http":
        return b + 2 * node + 1
    raise PlanError(f"no tunnel for service {service!r}")


def tunnel_specs(derived: dict, base: Optional[int] = None) -> List[dict]:
    """One entry per forwarded port to every REMOTE node: name, host, local port, remote port."""
    specs = []
    for n in derived["node"]:
        if n["local"]:
            continue
        for svc, remote in (("grpc", n["grpc"]), ("http", n["http_port"])):
            specs.append({"name": f"node{n['i']}.{svc}", "node": n["i"], "service": svc, "host": n["host"],
                          "local_port": tunnel_port(n["i"], svc, base), "remote_port": remote})
    return specs


def tunnel_argv(host: dict, specs: Sequence[dict], reverse: bool = False) -> List[str]:
    """The `ssh` command line for ONE host's tunnels: no remote command (-N), a failed forward or a dead link ends the process (so the harness
    sees it), no password prompt. With `reverse` (Story 27.6) the REMOTE host's `remote_port` leads to this host's `local_port` (`ssh -R`)."""
    argv = ["ssh", "-N", "-o", "ExitOnForwardFailure=yes", "-o", "BatchMode=yes", "-o", "ServerAliveInterval=5", "-o", "ServerAliveCountMax=3"]
    for s in specs:
        if s["host"] == host["name"]:
            here, there = s["local_port"], s["remote_port"]
            argv += ["-R", f"127.0.0.1:{there}:127.0.0.1:{here}"] if reverse else ["-L", f"127.0.0.1:{here}:127.0.0.1:{there}"]
    argv.append(host["ssh"])
    return argv


# ---- clock offset --------------------------------------------------------------------------------------------------
Sample = Tuple[float, float, float]        # (local time before the request, the remote clock's reading, local time after the reply)


def cristian(samples: Sequence[Sample], keep: int = 5) -> dict:
    """Cristian's estimate over round trips. Each sample says: the remote clock read `r` at some instant between `t0` and `t1` of the local clock, so
    (remote - local) is `r - (t0 + t1) / 2` give or take half the round trip. The `keep` samples with the smallest round trip are the tightest; the
    offset is their median and its bound is the largest distance of any of them from it PLUS half the smallest round trip (the asymmetry a round
    trip cannot see). Seconds; positive offset = the remote clock is ahead."""
    if not samples:
        raise ValueError("no samples")
    rows = []
    for t0, r, t1 in samples:
        if t1 < t0:
            raise ValueError("a sample ends before it starts")
        rows.append((t1 - t0, r - (t0 + t1) / 2.0))
    rows.sort()
    best = rows[: max(1, min(keep, len(rows)))]
    off = statistics.median(o for _, o in best)
    spread = max(abs(o - off) for _, o in best)
    return {"offset_s": off, "bound_s": spread + best[0][0] / 2.0, "rtt_min_s": best[0][0], "rtt_median_s": statistics.median(r for r, _ in rows),
            "samples": len(rows), "kept": len(best)}


def cross_host_figure(value_s: float, bound_s: float) -> dict:
    """A cross-host time difference is only a difference of two clocks. Below TWICE the offset bound it is not a measurement: report `<= bound`
    (spec, Clocks). Returns {"text", "reportable"}."""
    if abs(value_s) < 2.0 * bound_s:
        return {"text": f"<= {2.0 * bound_s * 1000:.2f} ms", "reportable": False}
    return {"text": f"{value_s * 1000:.2f} ms", "reportable": True}


def main(argv: Optional[Sequence[str]] = None) -> int:
    argv = list(sys.argv[1:] if argv is None else argv)
    if len(argv) != 2 or argv[0] not in ("derive", "check"):
        print("usage: hostplan.py derive|check PLAN.json", file=sys.stderr)
        return 2
    try:
        d = derive(load_plan(argv[1]))
    except PlanError as e:
        print(f"host plan: {e}", file=sys.stderr)
        return 1
    if argv[0] == "derive":
        print(json.dumps(d))
    return 0


if __name__ == "__main__":
    sys.exit(main())
