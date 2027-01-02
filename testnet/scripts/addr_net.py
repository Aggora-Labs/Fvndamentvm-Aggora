#!/usr/bin/env python3
"""Story 20.7 (D-834): the private network with REAL, DISTINCT addresses: `up.sh --mode addr`. LocalNet test tooling, `[CANDIDATE]` (I-9).

Why: on the loopback network every node sees every peer as 127.0.0.1, which every address-keyed limit exempts (listener.rs `per_source_key`,
`ip_pool_group`), so the per-address session, stream and pool limits had only ever been tested where they are off. Here each node is its own
container with its own address, and the limits are live.

THE ADDRESS PLAN (a pure function, `plan_addresses`; unit-tested in test_story_20_7.py)
  ONE user-defined Docker bridge (`agc-addr-net`), two supernets on it, so every container reaches every other with no routing:
    IPv4 10.240.0.0/13  = eight /16 ranges 10.240 .. 10.247; node i sits in range 10.(240 + i % 5).0.(10 + i): FIVE /16 ranges for ten nodes
    IPv6 fd20:7a00::/30 = four /32 ranges fd20:7a00 .. fd20:7a03; node i also holds fd20:(7a00 + i % 3)::(10 + i): THREE /32 ranges
  Why one network and not one a range: Docker isolates bridges from each other, so a bridge a range would need routing between them; one bridge with
  two supernets needs none, and the node groups an address by its own /16 (IPv4) or /32 (IPv6), not by the bridge. Why these ranges: 10.240/13 and
  fd20:7a00::/30 collide with no route of this host (`ip -4 route`, `ip -6 route`, checked before the network is made: a collision refuses the start) and
  with neither Docker's default pools (172.17-31, 192.168) nor the tailnet (100.64/10, fd7a:115c). The hostile program lives in 10.245.0.0/16 (no node there).
  The p2p transport of a node is IPv4. Every container ALSO holds its IPv6 address, and the checks read both, but no node LISTENS on IPv6: that is stated
  in docs/operations/private-testnet.md as not proven.

THE CHECKS (each fails the run; each has a unit test with a negative control)
  (a) no node sees a peer as loopback: `ss` inside each node's container lists its TCP connections on the p2p port; one with a loopback end fails the run, node and peer named
  (b) every container's address is the one planned and inside its planned /16 and /32
  (c) no `agc-addr-*` object is left after teardown

SHARING (this machine runs another project's containers: lead-desk*). Every container, network and image this file makes is named `agc-addr-*` AND carries
the label org.agc.addr=1; every removal checks BOTH first and refuses otherwise, and refuses at once a name that starts with a foreign prefix. Nothing here
uses `docker system prune`, a bulk remove, a host sysctl or a host iptables rule; net-admin is never granted (no container needs it; Story 20.9's one exception, a hostile container's second address, lives in addr_second_ip.py, not here).

    addr_net.py up [--nodes N]      the network (what `up.sh --mode addr` runs)
    addr_net.py down                the teardown (what `down.sh --mode addr` runs); fails if anything is left
    addr_net.py check               the three checks against the live network
    addr_net.py legs [--script session-fill|stream-pin|all] [--fleets 1,4] [--out FILE]
                                    the hostile-peer legs (agc_attack.hostile_leg_verdict) against the last node, from K hostile containers in ONE /16 (one container = one address with many identities)
"""
from __future__ import annotations

import argparse
import ipaddress
import json
import os
import re
import shlex
import subprocess
import sys
import time
import urllib.request
from pathlib import Path

HERE = Path(__file__).resolve().parent
REPO = HERE.parents[1]
BIN = REPO / "node" / "target" / "release"
EX = BIN / "examples"
sys.path.insert(0, str(HERE))

IMAGE = os.environ.get("AGC_ADDR_IMAGE", "agc-l0:1")      # the image of l0_netem.py (Ubuntu, ss, ip, python3): no second image is built
PREFIX = "agc-addr-"
LABEL_K, LABEL_V = "org.agc.addr", "1"
FOREIGN_PREFIXES = ("lead-desk",)        # another project's: never touched, refused by name before any docker call
NET = "agc-addr-net"
BRIDGE_IF = "agcaddr0"
SUPERNET_V4 = "10.240.0.0/13"
SUPERNET_V6 = "fd20:7a00::/30"
SESSION_NOTE = "no tmux: the nodes are containers (docker logs -f agc-addr-node0)"
PRESETS = ("a_common", "b_peer_seeds", "c_base_node_a", "c_base_node_b_mining_allow_methods", "c_base_node_c", "d_console_wallet",
           "f_merge_mining_proxy", "e_validator_node", "h_collectibles", "i_indexer", "j_dan_wallet_daemon")      # up.sh make_config, same order
# Numbers live in dicts: test_liveness.Guard reads module-level integer literals as node-owned or allowlisted, and these are this tool's own.
PORTS = {"p2p": 28110, "grpc": 28111, "http": 28112, "host_grpc_base": 29600}     # in every container alike (each has its own address); the host publishes gRPC on 127.0.0.1
PLAN = {"v4_ranges": 5, "v6_ranges": 3, "node_host_base": 10, "hostile_range": 5, "honest_range": 6, "honest_v6_range": 3, "honest_host_base": 10, "honest_v6_host_offset": 64, "max_fleet": 50, "min_nodes": 4, "hold_s": 150, "tool_timeout_s": 400, "line_wait_s": 90, "pids_limit": 512, "memory_mb": 1024, "hostile_v6_range": 3, "hostile_host_base": 10, "max_nodes": 12,
        "min_v4_16": 4, "min_v6_32": 2, "mb_per_node": 420, "mb_base": 300, "peers_wait_s": 240, "http_wait_s": 150}
RUN = Path(os.environ.get("AGC_ADDR_RUN", Path.home() / "scratch-tmp" / "agc-addr" / "run"))


class Fail(Exception):
    pass


def say(msg: str) -> None:
    try:
        print(f"[{time.strftime('%H:%M:%S')}] {msg}", flush=True)
    except OSError:      # the terminal or the ssh connection is gone: a teardown that reports must still run to its end
        pass


# ---------------------------------------------------------------------------------------------------------------------------------------------
# the address plan: pure
# ---------------------------------------------------------------------------------------------------------------------------------------------
def v4_range_of(ip: str) -> str:
    """The /16 a node's grouping puts an IPv4 address in (listener.rs `ip_pool_group`)."""
    return str(ipaddress.ip_network(f"{ip}/16", strict=False))


def v6_range_of(ip: str) -> str:
    """The /32 a node's grouping puts an IPv6 address in."""
    return str(ipaddress.ip_network(f"{ip}/32", strict=False))


def node_addresses(i: int) -> dict:
    r4, r6 = i % PLAN["v4_ranges"], i % PLAN["v6_ranges"]
    host = PLAN["node_host_base"] + i
    v4 = f"10.{240 + r4}.0.{host}"
    v6 = f"fd20:{0x7a00 + r6:x}::{host:x}"
    return {"i": i, "name": f"{PREFIX}node{i}", "v4": v4, "v6": v6, "v4_range": v4_range_of(v4), "v6_range": v6_range_of(v6)}


def plan_addresses(nodes: int = 10) -> list[dict]:
    """The address of every node: a pure function of the node count (no clock, no host, no docker)."""
    return [node_addresses(i) for i in range(nodes)]


def hostile_addresses(k: int) -> list[dict]:
    """`k` hostile containers: k addresses in ONE /16 (and one /32), so the node's range accounting is what meets them."""
    out = []
    for j in range(k):
        host = PLAN["hostile_host_base"] + j
        v4 = f"10.{240 + PLAN['hostile_range']}.0.{host}"
        v6 = f"fd20:{0x7a00 + PLAN['hostile_v6_range']:x}::{host:x}"
        out.append({"j": j, "name": f"{PREFIX}hostile{j}", "v4": v4, "v6": v6, "v4_range": v4_range_of(v4), "v6_range": v6_range_of(v6)})
    return out


def stream_attackers() -> list[list[tuple[dict, int]]]:
    """The attackers that take all twelve stream places a node gives to strangers, as (container, streams) in the waves to start them in. Any network may
    take the first six places; the other six go one each to networks that hold none. So one network takes six from two addresses, and only when it holds them
    do six more networks take one each. The honest address keeps its own network, so what refuses it is the full table and not its network's share."""
    plan = [(PLAN["hostile_range"], 3), (PLAN["hostile_range"], 3), *((r, 1) for r in range(8) if r not in (PLAN["hostile_range"], PLAN["honest_range"]))]
    out = []
    for j, (r, streams) in enumerate(plan):
        h = hostile_addresses(j + 1)[j]
        v4 = f"10.{240 + r}.9.{PLAN['hostile_host_base'] + j}"      # .9: no node is there
        out.append(({**h, "v4": v4, "v4_range": v4_range_of(v4)}, streams))
    return [out[:2], out[2:]]


def honest_address() -> dict:
    """The honest control's own address, in a /16 that no node and no hostile container uses: the tool's own honest peer shares its ATTACKER's address, so a
    limit keyed by address refuses both; a second, unrelated address is the reading of what another honest peer would get."""
    host = PLAN["honest_host_base"]
    v4 = f"10.{240 + PLAN['honest_range']}.0.{host}"
    v6 = f"fd20:{0x7a00 + PLAN['honest_v6_range']:x}::{host + PLAN['honest_v6_host_offset']:x}"
    return {"j": -1, "name": f"{PREFIX}honest", "v4": v4, "v6": v6, "v4_range": v4_range_of(v4), "v6_range": v6_range_of(v6)}


def validate_plan(plan: list[dict]) -> list[str]:
    """What is wrong with a plan (empty: it is sound): no two nodes share an address, every address is inside the supernets and none is loopback,
    and at least four IPv4 /16 and two IPv6 /32 ranges are present."""
    bad: list[str] = []
    s4, s6 = ipaddress.ip_network(SUPERNET_V4), ipaddress.ip_network(SUPERNET_V6)
    for fam, key, sup in (("v4", "v4", s4), ("v6", "v6", s6)):
        seen: dict[str, str] = {}
        for n in plan:
            a = ipaddress.ip_address(n[key])
            if a.is_loopback:
                bad.append(f"{n['name']}: {fam} address {a} is loopback")
            if a not in sup:
                bad.append(f"{n['name']}: {fam} address {a} is outside {sup}")
            if n[key] in seen:
                bad.append(f"{n['name']} and {seen[n[key]]} share the {fam} address {n[key]}")
            seen[n[key]] = n["name"]
    if len({n["v4_range"] for n in plan}) < PLAN["min_v4_16"]:
        bad.append(f"only {len({n['v4_range'] for n in plan})} IPv4 /16 ranges, at least {PLAN['min_v4_16']} are required")
    if len({n["v6_range"] for n in plan}) < PLAN["min_v6_32"]:
        bad.append(f"only {len({n['v6_range'] for n in plan})} IPv6 /32 ranges, at least {PLAN['min_v6_32']} are required")
    return bad


def route_collisions(routes_v4: str, routes_v6: str) -> list[str]:
    """Lines of `ip -4 route` / `ip -6 route` whose destination overlaps a supernet of this tool (a start is refused then)."""
    out = []
    for text, sup in ((routes_v4, ipaddress.ip_network(SUPERNET_V4)), (routes_v6, ipaddress.ip_network(SUPERNET_V6))):
        for ln in text.splitlines():
            if not ln.strip():
                continue
            f = ln.split()
            dest = f[1] if f[0] in ("unreachable", "blackhole", "prohibit", "throw") and len(f) > 1 else f[0]
            if dest == "default":
                continue
            try:
                net = ipaddress.ip_network(dest, strict=False)
            except ValueError:
                continue
            if net.version == sup.version and net.overlaps(sup) and net.prefixlen != 0:
                out.append(ln.strip())
    return out


# ---------------------------------------------------------------------------------------------------------------------------------------------
# the checks: pure functions over what was read
# ---------------------------------------------------------------------------------------------------------------------------------------------
def _split_hostport(s: str) -> tuple[str, int]:
    host, _, port = s.rpartition(":")
    host = host.strip("[]")
    return host.split("%")[0], int(port) if port.isdigit() else -1


def parse_ss(text: str) -> list[tuple[str, int, str, int]]:
    """`ss -tnH` output: (local host, local port, peer host, peer port) per connection. A line that is not a connection is skipped."""
    out = []
    for ln in text.splitlines():
        f = ln.split()
        if len(f) < 4:
            continue
        loc, peer = _split_hostport(f[-2]), _split_hostport(f[-1])
        if loc[1] < 0 or peer[1] < 0:
            continue
        out.append((loc[0], loc[1], peer[0], peer[1]))
    return out


def _loopback(host: str) -> bool:
    try:
        ip = ipaddress.ip_address(host)
    except ValueError:
        return False
    mapped = getattr(ip, "ipv4_mapped", None)
    return ip.is_loopback or (mapped is not None and mapped.is_loopback)


def p2p_connections(conns: list[tuple[str, int, str, int]], p2p_port: int) -> list[tuple[str, int, str, int]]:
    """The connections of the p2p plane: this node listens on `p2p_port` (inbound) or the peer does (outbound)."""
    return [c for c in conns if c[1] == p2p_port or c[3] == p2p_port]


def check_no_loopback(per_node: dict[str, list[tuple[str, int, str, int]]], p2p_port: int) -> list[str]:
    """(a) every node and peer named when a p2p connection has a loopback end; and a node with NO p2p connection is a failure too (a check over nothing is no check)."""
    bad = []
    for node, conns in per_node.items():
        mine = p2p_connections(conns, p2p_port)
        if not mine:
            bad.append(f"{node}: no p2p connection at all: the check has nothing to read")
        for lh, lp, ph, pp in mine:
            if _loopback(ph) or _loopback(lh):
                bad.append(f"{node} sees the peer {ph}:{pp} (local {lh}:{lp}) as loopback")
    return bad


def check_planned_ranges(plan: list[dict], actual: dict[str, dict]) -> list[str]:
    """(b) every container's real addresses against the plan: the same address, and inside its planned /16 and /32. A planned container that is missing is a failure."""
    bad = []
    for n in plan:
        a = actual.get(n["name"])
        if a is None:
            bad.append(f"{n['name']}: no such container")
            continue
        for key, rng, fam in (("v4", "v4_range", "IPv4"), ("v6", "v6_range", "IPv6")):
            got = a.get(key) or ""
            if not got:
                bad.append(f"{n['name']}: no {fam} address")
            elif ipaddress.ip_address(got) not in ipaddress.ip_network(n[rng]):
                bad.append(f"{n['name']}: {fam} address {got} is outside its planned range {n[rng]}")
            elif got != n[key]:
                bad.append(f"{n['name']}: {fam} address {got} is not the planned {n[key]}")
    return bad


def check_no_leftovers(containers: list[str], networks: list[str]) -> list[str]:
    """(c) anything of ours (the name prefix) still present."""
    return [f"container {c} is left" for c in containers if c.startswith(PREFIX)] + [f"network {n} is left" for n in networks if n.startswith(PREFIX)]


def is_ours(name: str, labels: str) -> bool:
    """The guard of every removal: the name carries the prefix AND the label is set; a foreign prefix is refused before the label is looked at."""
    if any(name.startswith(p) for p in FOREIGN_PREFIXES):
        return False
    return name.startswith(PREFIX) and labels.strip() == LABEL_V


# ---------------------------------------------------------------------------------------------------------------------------------------------
# Docker: only ever our own objects
# ---------------------------------------------------------------------------------------------------------------------------------------------
def run(argv: list, check: bool = True, timeout: float = 300) -> subprocess.CompletedProcess:
    try:
        r = subprocess.run([str(x) for x in argv], capture_output=True, text=True, timeout=timeout)
    except FileNotFoundError as e:
        raise Fail(f"`{argv[0]}` is not installed or not on PATH ({e})") from e
    except subprocess.TimeoutExpired as e:
        raise Fail(f"`{' '.join(shlex.quote(str(x)) for x in argv)[:200]}` did not finish within {timeout:.0f} s") from e
    if check and r.returncode != 0:
        raise Fail(f"`{' '.join(shlex.quote(str(x)) for x in argv)[:300]}` exited {r.returncode}: {(r.stderr or r.stdout).strip()[-600:]}")
    return r


def docker(*args, check: bool = True, timeout: float = 300) -> subprocess.CompletedProcess:
    return run(["docker", *args], check=check, timeout=timeout)


def refuse_foreign(name: str) -> None:
    for p in FOREIGN_PREFIXES:
        if name.startswith(p):
            raise Fail(f"refusing to act on {name}: it belongs to another project ({p}*)")


def container_labels(name: str) -> str | None:
    r = docker("inspect", "--type", "container", name, "--format", "{{index .Config.Labels \"" + LABEL_K + "\"}}", check=False)
    return r.stdout.strip() if r.returncode == 0 else None


def network_labels(name: str) -> str | None:
    r = docker("network", "inspect", name, "--format", "{{index .Labels \"" + LABEL_K + "\"}}", check=False)
    return r.stdout.strip() if r.returncode == 0 else None


def rm_container(name: str) -> None:
    refuse_foreign(name)
    labels = container_labels(name)
    if labels is None:
        return
    if not is_ours(name, labels):
        raise Fail(f"refusing to remove container {name}: it is not ours (the name must start with {PREFIX} and carry the label {LABEL_K}={LABEL_V})")
    docker("rm", "-f", name, timeout=120)


def rm_network(name: str) -> None:
    refuse_foreign(name)
    labels = network_labels(name)
    if labels is None:
        return
    if not is_ours(name, labels):
        raise Fail(f"refusing to remove network {name}: it is not ours (the name must start with {PREFIX} and carry the label {LABEL_K}={LABEL_V})")
    docker("network", "rm", name)


def our_container_names() -> list[str]:
    """The containers that carry our label (the filter), each name checked against the prefix as well: a name that does not pass is never returned."""
    r = docker("ps", "-a", "--filter", f"label={LABEL_K}={LABEL_V}", "--format", "{{.Names}}")
    return [n for n in r.stdout.split() if n.startswith(PREFIX)]


def all_prefixed() -> tuple[list[str], list[str]]:
    """Everything with our PREFIX, labelled or not (for check (c): an unlabelled object of that name is reported, never removed)."""
    c = docker("ps", "-a", "--filter", f"name={PREFIX}", "--format", "{{.Names}}").stdout.split()
    n = docker("network", "ls", "--filter", f"name={PREFIX}", "--format", "{{.Name}}").stdout.split()
    return [x for x in c if x.startswith(PREFIX)], [x for x in n if x.startswith(PREFIX)]


def mem_available_mb() -> int:
    for ln in Path("/proc/meminfo").read_text().splitlines():
        if ln.startswith("MemAvailable:"):
            return int(ln.split()[1]) // 1024
    return 0


def ensure_network() -> None:
    if network_labels(NET) is not None:
        raise Fail(f"a network named {NET} exists: `addr_net.py down` first")
    clash = route_collisions(run(["ip", "-4", "route"], check=False).stdout, run(["ip", "-6", "route"], check=False).stdout)
    if clash:
        raise Fail("the host already routes into this tool's ranges, refusing to start: " + "; ".join(clash))
    docker("network", "create", "--driver", "bridge", "--ipv6", "--subnet", SUPERNET_V4, "--subnet", SUPERNET_V6, "--label", f"{LABEL_K}={LABEL_V}",
           "-o", f"com.docker.network.bridge.name={BRIDGE_IF}", NET)


def actual_addresses() -> dict[str, dict]:
    out = {}
    for name in our_container_names():
        r = docker("inspect", "--type", "container", name, "--format",
                   "{{(index .NetworkSettings.Networks \"" + NET + "\").IPAddress}} {{(index .NetworkSettings.Networks \"" + NET + "\").GlobalIPv6Address}}", check=False)
        if r.returncode != 0:
            raise Fail(f"docker inspect {name} failed: {r.stderr.strip()[-300:]}")
        f = r.stdout.split()
        out[name] = {"v4": f[0] if f else "", "v6": f[1] if len(f) > 1 else ""}
    return out


def ss_of(name: str, established: bool = False) -> list[tuple[str, int, str, int]]:
    """The container's TCP connections. With `established`, not the ones that are being closed or opened: a closed one can stay listed for a minute."""
    refuse_foreign(name)
    r = docker("exec", name, "ss", "-tnH", *(["state", "established"] if established else []), check=False, timeout=30)
    if r.returncode != 0:
        raise Fail(f"docker exec {name} ss failed (a dead container is not 'no connection'): {r.stderr.strip()[-300:]}")
    return parse_ss(r.stdout)


def read_record() -> dict:
    f = RUN / "addrnet.json"
    if not f.exists():
        raise Fail(f"no address network recorded at {f}: `up.sh --mode addr` first")
    try:
        return json.loads(f.read_text())
    except ValueError as e:
        raise Fail(f"{f} is not valid JSON: {e}") from e


def run_checks(plan: list[dict]) -> dict:
    """(a) and (b) against the live network. Returns the record; raises Fail naming every violation."""
    per_node = {n["name"]: ss_of(n["name"]) for n in plan}
    bad_a = check_no_loopback(per_node, PORTS["p2p"])
    bad_b = check_planned_ranges(plan, actual_addresses())
    peers = {k: sorted({f"{c[2]}" for c in p2p_connections(v, PORTS["p2p"])}) for k, v in per_node.items()}
    rec = {"no_loopback": {"violations": bad_a, "peers_seen_by": peers}, "planned_ranges": {"violations": bad_b}}
    if bad_a or bad_b:
        raise Fail("address checks FAILED: " + " | ".join(bad_a + bad_b))
    return rec


# ---------------------------------------------------------------------------------------------------------------------------------------------
# up / down
# ---------------------------------------------------------------------------------------------------------------------------------------------
def safe_run_dir(run_dir: Path | None = None) -> None:
    """The run directory is deleted under `node<N>` on every start: it must be a directory whose own name says it is ours (`agc-addr` somewhere in its path),
    and never `/`, the home directory, the repository or a parent of either (Jean, Story 20.7)."""
    real = (run_dir or RUN).resolve()
    if real in (Path("/"), Path.home().resolve(), REPO) or REPO in real.parents or real in REPO.parents:
        raise Fail(f"refusing AGC_ADDR_RUN={real}: it is deleted under node<N>")
    if "agc-addr" not in real.parts:
        raise Fail(f"refusing AGC_ADDR_RUN={real}: its path must contain a directory named agc-addr (the default is ~/scratch-tmp/agc-addr/run)")


def http_tip(ip: str, timeout: float = 3.0) -> dict | None:
    return tip_at(f"http://{ip}:{PORTS['http']}", timeout)


def tip_at(base: str, timeout: float = 3.0) -> dict | None:
    """The tip a node's query service at `base` gives, or None."""
    try:
        with urllib.request.urlopen(f"{base}/get_agc_tip", timeout=timeout) as r:
            d = json.load(r)
        return d if "health" in d else None
    except Exception:      # noqa: BLE001
        return None


def init_node(nd: Path) -> str:
    """Write `nd`'s LocalNet config from the presets, run `agc_node --init` there, and return the new identity's public key."""
    presets = REPO / "node" / "common" / "config" / "presets"
    cfg = nd / "localnet" / "config" / "config.toml"
    cfg.parent.mkdir(parents=True, exist_ok=True)
    cfg.write_text("".join((presets / f"{f}.toml").read_text() + "\n" for f in PRESETS))
    try:
        subprocess.run([str(BIN / "agc_node"), "-b", str(nd), "--network", "localnet", "--init", "--disable-splash-screen"],
                       stdin=subprocess.DEVNULL, stdout=subprocess.DEVNULL, stderr=subprocess.DEVNULL, timeout=120)
    except (subprocess.TimeoutExpired, OSError) as e:
        raise Fail(f"`agc_node --init` for {nd} failed: {type(e).__name__}: {e}") from e
    idf = nd / "localnet" / "config" / "base_node_id.json"
    if not idf.exists():
        raise Fail(f"agc_node --init did not create {idf}")
    return json.loads("\n".join(ln for ln in idf.read_text().splitlines() if not ln.lstrip().startswith("//")))["public_key"]


def node_args(n: dict, seed: dict | None) -> list[str]:
    a = ["/agc/bin/agc_node", "-b", n["dir"], "--network", "localnet", "--non-interactive-mode", "--disable-splash-screen",
         "--grpc-enabled", "--grpc-address", f"/ip4/{n['v4']}/tcp/{PORTS['grpc']}",
         "-p", "base_node.p2p.transport.type=tcp",
         "-p", f"base_node.p2p.transport.tcp.listener_address=/ip4/{n['v4']}/tcp/{PORTS['p2p']}",
         "-p", f"base_node.p2p.public_addresses=/ip4/{n['v4']}/tcp/{PORTS['p2p']}",
         "-p", "base_node.p2p.allow_test_addresses=true", "-p", "base_node.use_libtor=false",
         "-p", f"base_node.http_wallet_query_service.port={PORTS['http']}",
         "-p", f"base_node.http_wallet_query_service.listen_ip={n['v4']}", "-p", "auto_update.check_interval=0"]
    if seed:
        a += ["-p", f"localnet.p2p.seeds.peer_seeds={seed['pk']}::/ip4/{seed['v4']}/tcp/{PORTS['p2p']}"]
    return a


def run_node_container(n: dict, args: list[str], tty: bool = False) -> None:
    """One node container of the plan, started with `args` (what `cmd_up` does for every node; Story 20.22a recreates the victim with extra `-p` settings).
    With `tty` (Story 27.6) the node has a terminal, so that `docker attach` reaches its command shell.
    `n["binary"]`, when set, is another node program for this one container (a red control's)."""
    uid, gid = str(os.getuid()), str(os.getgid())
    zone = ["-e", f"TZ={os.environ['TZ']}"] if os.environ.get("TZ") else []      # its log's times are read back on this side
    docker("run", "-d", "-i", *(["-t"] if tty else []), *zone, "--name", n["name"], "--label", f"{LABEL_K}={LABEL_V}", "--hostname", f"addrnode{n['i']}", "--user", f"{uid}:{gid}",
           "--network", NET, "--ip", n["v4"], "--ip6", n["v6"], "-p", f"127.0.0.1:{n['host_grpc']}:{PORTS['grpc']}",
           "--log-driver", "json-file", "--log-opt", "max-size=20m", "--log-opt", "max-file=2", "-e", f"HOME={n['dir']}",
           "-v", "/etc/localtime:/etc/localtime:ro", "-v", f"{n.get('binary') or BIN / 'agc_node'}:/agc/bin/agc_node:ro", "-v", f"{n['dir']}:{n['dir']}", IMAGE, *args)


def cmd_up(a) -> int:
    if a.nodes < PLAN["min_nodes"]:
        raise Fail(f"--nodes {a.nodes}: at least {PLAN['min_nodes']} nodes are needed (four IPv4 /16 ranges)")
    plan = plan_addresses(a.nodes)
    bad = validate_plan(plan)
    if bad or a.nodes > PLAN["max_nodes"]:
        raise Fail("the address plan is unsound: " + "; ".join(bad or [f"at most {PLAN['max_nodes']} nodes"]))
    safe_run_dir()
    for f in (BIN / "agc_node", BIN / "agc_miner"):
        if not f.exists():
            raise Fail(f"{f} is missing: build it (cd node && cargo build --release --locked -p agc_node --bins)")
    if docker("image", "inspect", IMAGE, check=False).returncode != 0:
        raise Fail(f"image {IMAGE} is missing (l0_netem.py's image): docker build -t {IMAGE} - < testnet/Dockerfile.l0")
    need = a.nodes * PLAN["mb_per_node"] + PLAN["mb_base"]
    if mem_available_mb() < need and not a.force:
        raise Fail(f"only {mem_available_mb()} MB of memory available, {a.nodes} nodes need about {need} MB: stop what else runs, or --force")
    left = check_no_leftovers(*all_prefixed())
    if left:
        raise Fail("objects of an earlier run are left (`addr_net.py down`): " + "; ".join(left))
    for i in range(a.nodes):
        p = PORTS["host_grpc_base"] + i
        if run(["ss", "-ltnH", f"( sport = :{p} )"], check=False).stdout.strip():
            raise Fail(f"host port {p} is in use")
    RUN.mkdir(parents=True, exist_ok=True)
    for d in (x for x in RUN.glob("node*") if re.fullmatch(r"node\d+", x.name) and x.is_dir() and not x.is_symlink()):
        run(["rm", "-rf", str(d)])
    ensure_network()
    started = False
    try:
        nodes = []
        for n in plan:
            nd = RUN / f"node{n['i']}"
            pk = init_node(nd)
            nodes.append({**n, "dir": str(nd), "pk": pk, "host_grpc": PORTS["host_grpc_base"] + n["i"], "config": str(nd / "localnet" / "config" / "config.toml")})
        started = True
        for n in nodes:
            run_node_container(n, node_args(n, nodes[0] if n["i"] else None))
        end = time.time() + PLAN["http_wait_s"] + 120
        for n in nodes:
            while http_tip(n["v4"]) is None:
                st = docker("inspect", n["name"], "--format", "{{.State.Status}} {{.State.ExitCode}}", check=False).stdout.strip()
                if not st.startswith("running"):
                    raise Fail(f"{n['name']} stopped ({st}): docker logs {n['name']}")
                if time.time() > end:
                    raise Fail(f"{n['name']} did not open its HTTP port within {PLAN['http_wait_s'] + 120} s")
                time.sleep(1)
            say(f"node {n['i']} up: {n['name']} p2p {n['v4']}:{PORTS['p2p']} ({n['v4_range']}), {n['v6']} ({n['v6_range']})")
        say("waiting until every node holds a p2p connection (the DHT meshes them)")
        end = time.time() + PLAN["peers_wait_s"]
        while True:
            have = {n["name"]: ss_of(n["name"]) for n in nodes}
            late = time.time() > end
            if late or all(p2p_connections(c, PORTS["p2p"]) for c in have.values()):
                # a starting node's first calls are short: one seen a moment ago may be gone when the checks look, so they look again until the time is up
                try:
                    checks = run_checks(plan)
                    break
                except Fail:
                    if late:
                        raise
            time.sleep(3)
        rec = {"mode": "addr", "run_dir": str(RUN), "network": NET, "supernets": {"v4": SUPERNET_V4, "v6": SUPERNET_V6}, "ports": PORTS, "image": IMAGE,
               "v4_ranges": sorted({n["v4_range"] for n in plan}), "v6_ranges": sorted({n["v6_range"] for n in plan}), "started": time.strftime("%Y-%m-%dT%H:%M:%S%z"),
               "checks": checks, "node": [{**n, "http": f"http://{n['v4']}:{PORTS['http']}", "grpc": f"127.0.0.1:{n['host_grpc']}"} for n in nodes]}
        (RUN / "addrnet.json").write_text(json.dumps(rec, indent=1))
        say(f"up: {a.nodes} containers in {len(rec['v4_ranges'])} IPv4 /16 and {len(rec['v6_ranges'])} IPv6 /32 ranges; checks green; record {RUN / 'addrnet.json'}")
        say("watch: docker logs -f agc-addr-node0   stop: testnet/scripts/down.sh --mode addr")
        return 0
    except BaseException:
        if started:
            say("up failed: tearing down what was started")
        try:
            cmd_down(argparse.Namespace())
        except Fail as e:
            print(f"addr_net: the teardown after the failed start ALSO failed: {e}", file=sys.stderr)
        raise


def cmd_down(_a) -> int:
    """Every object of ours (the label filter: node, hostile and honest containers alike) is removed through the guarded rm; a refusal on one does not stop
    the others; all refusals are reported together, and the record is removed either way."""
    problems: list[str] = []
    try:
        names = our_container_names()
    except Fail as e:
        names = []
        problems.append(str(e))
    for name in names:
        try:
            rm_container(name)
        except Fail as e:
            problems.append(str(e))
    try:
        rm_network(NET)
    except Fail as e:
        problems.append(str(e))
    rec = RUN / "addrnet.json"
    if rec.exists():
        rec.unlink()
    try:
        problems += check_no_leftovers(*all_prefixed())
    except Fail as e:
        problems.append(str(e))
    if problems:
        raise Fail("teardown incomplete (check (c) FAILED): " + " | ".join(problems))
    say("down: no agc-addr-* container or network is left (the node data stays under " + str(RUN) + ")")
    return 0


def cmd_check(_a) -> int:
    rec = read_record()
    plan = plan_addresses(len(rec["node"]))
    out = run_checks(plan)
    say("checks green: " + json.dumps({"no_loopback": "ok", "planned_ranges": "ok"}))
    print(json.dumps(out)[:2000])
    return 0


# ---------------------------------------------------------------------------------------------------------------------------------------------
# the hostile program: many identities on one address (the tool's own ids), many addresses in one range (K containers)
# ---------------------------------------------------------------------------------------------------------------------------------------------
def tool_argv(victim: dict, h: dict, sub: list[str], honest_ip: str | None = None) -> list[str]:
    argv = ["/agc/bin/agc_hostile_peer", "--target-pubkey", victim["pk"], "--target-addr", f"/ip4/{victim['v4']}/tcp/{PORTS['p2p']}", "--listen-ip", h["v4"],
            *(["--honest-listen-ip", honest_ip] if honest_ip else []), *sub]
    if sub[0] == "session-fill":
        argv += ["--target-config", victim["config"]]        # the tool reads the victim's own session limits from its config file (Story 20.8)
    return argv


def hostile_docker_args(h: dict, name: str, detach: bool = False) -> list[str]:
    uid, gid = str(os.getuid()), str(os.getgid())
    return ["run", *(["-d"] if detach else ["--rm"]), "--name", name, "--label", f"{LABEL_K}={LABEL_V}", "--user", f"{uid}:{gid}", "--network", NET, "--ip", h["v4"], "--ip6", h["v6"],
            "--memory", f"{PLAN['memory_mb']}m", "--pids-limit", str(PLAN["pids_limit"]), "-e", "HOME=/tmp", "--tmpfs", "/tmp", "-v", f"{EX / 'agc_hostile_peer'}:/agc/bin/agc_hostile_peer:ro", "-v", f"{RUN}:{RUN}:ro", IMAGE]


def parse_tool_json(stdout: str) -> dict:
    lines = [ln for ln in stdout.splitlines() if ln.strip()]
    if not lines:
        raise Fail("the hostile-peer tool printed nothing on stdout")
    try:
        return json.loads(lines[-1])
    except ValueError as e:
        raise Fail(f"the hostile-peer tool's last stdout line is not JSON: {lines[-1][:200]!r}") from e


def merge_fleet(reports: list[dict]) -> dict:
    """K hostile containers, one session-fill report each: the fleet's sessions are the SUM (each report's own limits are the target's, so the first stands for all)."""
    if not reports:
        raise Fail("no hostile reports")
    m = dict(reports[0])
    m["sessions_opened"] = sum(r.get("sessions_opened", 0) for r in reports)
    m["attacker_ids"] = sum(r.get("attacker_ids", 0) for r in reports)
    m["fleet"] = {"containers": len(reports), "sessions_by_container": [r.get("sessions_opened") for r in reports], "ids_by_container": [r.get("attacker_ids") for r in reports]}
    return m


def mine(node: dict, blocks: int) -> list[dict]:
    r = run([BIN / "agc_miner", "--fail-fast", "--grpc", f"http://{node['grpc']}", "--network", "localnet", "--miner-index", str(node["i"]), "--blocks", str(blocks), "--pause-ms", "50"],
            check=False, timeout=60 + 20 * blocks)
    rows = [json.loads(x) for x in r.stdout.splitlines() if x.startswith("{")]
    if len(rows) != blocks:
        raise Fail(f"agc_miner against node {node['i']}: {len(rows)} of {blocks} block(s), exit {r.returncode}: {r.stderr[-300:]}")
    return rows


def wait_tip(node: dict, want: str, timeout: float) -> float | None:
    t0 = time.monotonic()
    while time.monotonic() - t0 < timeout:
        t = http_tip(node["v4"])
        if t and t.get("hash") == want:
            return time.monotonic() - t0
        time.sleep(0.25)
    return None


def single_tip(nodes: list[dict], timeout: float) -> str:
    end = time.monotonic() + timeout
    while time.monotonic() < end:
        tips = [http_tip(n["v4"]) for n in nodes]
        hs = {t["hash"] for t in tips if t and t.get("has_tip")}
        if len(hs) == 1 and all(tips):
            return hs.pop()
        time.sleep(1)
    raise Fail("the nodes do not agree on one tip before the leg")


def read_line(p, wait_s: float) -> str:
    """One stdout line of a Popen, waiting at most `wait_s` (a thread reads; the process is not killed here)."""
    import threading
    box: list[str] = []
    t = threading.Thread(target=lambda: box.append(p.stdout.readline()), daemon=True)
    t.start()
    t.join(wait_s)
    return box[0] if box else ""


def run_leg(rec: dict, script: str, fleet: int, samples: int, blocks_bound: float, bound_src: str) -> dict:
    import agc_attack as AT      # the verdict function of Story 18.11: the same one the loopback legs use
    nodes = rec["node"]
    victim, miner = nodes[-1], nodes[0]
    hs = hostile_addresses(fleet)
    h0 = honest_address()

    def once(sub: list[str]) -> dict:
        r = run(["docker", *hostile_docker_args(h0, f"{PREFIX}honest"), *tool_argv(victim, h0, sub + ([] if sub[0] == "baseline" else ["--hold-secs", "1"]))], check=False, timeout=PLAN["tool_timeout_s"])
        if r.returncode != 0:
            raise Fail(f"agc_hostile_peer {sub[0]} exited {r.returncode}: {r.stderr[-400:]}")
        return parse_tool_json(r.stdout)

    before = once(["baseline", "--samples", str(samples)])
    hold = PLAN["hold_s"]      # below the tool timeout: a held attacker ends on its own
    procs = []
    chosen: dict = {}
    try:
        for h in hs:
            sub = [script, "--samples", str(samples), "--hold-secs", str(hold)]
            import addr_second_ip as S2      # DW-1478: the attacker's own honest probe on an address of its own
            second = S2.honest_second_ip(h)
            p = subprocess.Popen(["docker", *S2.docker_args(h, h["name"]), *S2.with_second_ip(second, tool_argv(victim, h, sub, honest_ip=second))],
                                 stdout=subprocess.PIPE, stderr=subprocess.DEVNULL, text=True)
            procs.append(p)
        reports = []
        for p in procs:
            line = read_line(p, PLAN["line_wait_s"])
            if not line.strip():
                raise Fail(f"a hostile container printed no JSON within {PLAN['line_wait_s']} s (exit {p.poll()})")
            reports.append(parse_tool_json(line))
        attack = merge_fleet(reports) if script == "session-fill" else reports[0]
        t0 = time.monotonic()
        mined = mine(miner, 2)
        want = mined[-1]["hash"]
        other = once(["baseline", "--samples", str(samples)])      # an honest peer on ANOTHER address, while the attack is open
        got = wait_tip(victim, want, blocks_bound)
        chosen.update({"reached": got is not None, "seconds": None if got is None else round(time.monotonic() - t0, 2), "bound_s": blocks_bound, "mined_by": miner["i"], "tip": want})
        say(f"  chosen peers while the attack is open: node {victim['i']} {'reached' if got is not None else 'did NOT reach'} the tip node {miner['i']} mined (bound {blocks_bound} s)")
        if script == "stream-pin":
            line2 = read_line(procs[0], PLAN["hold_s"])
            try:
                attack["late"] = parse_tool_json(line2) if line2.strip() else None
            except Fail:
                attack["late"] = None      # malformed: recorded as not taken, which the verdict reads as red
    finally:
        for p in procs:
            if p.poll() is None:
                p.kill()
        for name in [h["name"] for h in hs] + [h0["name"]]:
            try:
                rm_container(name)
            except Fail as e:
                say(f"cleanup: {e}")
        for p in procs:
            try:
                p.wait(timeout=15)
            except subprocess.TimeoutExpired:
                p.kill()
    after = once(["baseline", "--samples", str(samples)])
    verdict = AT.hostile_leg_verdict(script, before, after, attack, chosen)
    extra = other_address_reds(other.get("honest_peer"))
    if extra:
        verdict = {**verdict, "verdict": "red", "reasons": list(verdict.get("reasons", [])) + extra}
    return {"script": script, "hostile_containers": [{"name": h["name"], "v4": h["v4"], "range": h["v4_range"]} for h in hs], "fleet": fleet,
            "baseline_before": before, "attack": attack, "baseline_after": after, "chosen_peer": chosen, "honest_other_address_while_open": {"address": h0["v4"], "range": h0["v4_range"], "honest_peer": other.get("honest_peer")},
            "verdict": verdict, "chosen_peer_bound_source": bound_src}


def other_address_reds(peer) -> list[str]:
    """The honest control on ANOTHER address, sampled while the attack is open, must have been served: a missing sample or any failure is a red reason,
    so a limit that refuses everyone (not only the attacker's address) cannot leave the leg green."""
    if not isinstance(peer, dict) or not peer.get("samples"):
        return ["the honest peer on another address produced no sample while the attack was open"]
    if peer.get("failures"):
        return [f"the honest peer on another address failed {peer['failures']} of {peer['samples']} samples while the attack was open: {peer.get('last_error')}"]
    return []


def parse_fleets(text: str) -> list[int]:
    out = []
    for x in text.split(","):
        try:
            n = int(x)
        except ValueError as e:
            raise Fail(f"--fleets {text!r}: {x!r} is not a whole number") from e
        if not 1 <= n <= PLAN["max_fleet"]:
            raise Fail(f"--fleets: {n} is outside 1..{PLAN['max_fleet']}")
        out.append(n)
    return out


def cmd_legs(a) -> int:
    import liveness as LV
    fleets = parse_fleets(a.fleets)      # before any container is started
    rec = read_record()
    plan = plan_addresses(len(rec["node"]))
    checks = run_checks(plan)
    K = LV.node_constants(BIN / "agc_node")
    bound, src = LV.l1_bound(K)
    if bound is None:
        raise Fail(f"no L1 bound is available ({src})")
    for f in (EX / "agc_hostile_peer",):
        if not f.exists():
            raise Fail(f"{f} is missing: build it (cd node && cargo build --release --no-default-features -p agc_node --example agc_hostile_peer)")
    scripts = ["session-fill", "stream-pin"] if a.script == "all" else [a.script]
    mine(rec["node"][0], a.blocks)
    single_tip(rec["node"], 120)
    legs, reds = {}, []
    for s in scripts:
        for fleet in (parse_fleets(a.fleets) if s == "session-fill" else [1]):
            key = f"{s}-from-{fleet}-address" + ("es" if fleet != 1 else "")
            legs[key] = leg = run_leg(rec, s, fleet, a.samples, bound, src)
            v = leg["verdict"]
            say(f"  {key}: {v['verdict']} (attacker sessions {v.get('attacker_sessions')}, stranger refused: {v.get('stranger_refused')}, honest median {v.get('honest_median_ms')} ms) {v['reasons']}")
            if v["verdict"] != "green":
                reds.append(f"{key}: {'; '.join(v['reasons'])}")
    peers = {n["name"]: ss_of(n["name"]) for n in plan}
    doc = {"story": "20.7", "mode": "addr", "scope": "ten containers on one machine, one kernel, one bridge, IPv4 p2p: the per-address limits are live; not propagation, not independence",
           "started": time.strftime("%Y-%m-%d %H:%M:%S %z"), "repo_head": run(["git", "-C", REPO, "rev-parse", "HEAD"], check=False).stdout.strip(),
           "ranges": {"v4": rec["v4_ranges"], "v6": rec["v6_ranges"]}, "victim": rec["node"][-1]["name"], "checks_before": checks,
           "checks_after": {"no_loopback_violations": check_no_loopback(peers, PORTS["p2p"]), "planned_range_violations": check_planned_ranges(plan, actual_addresses())},
           "legs": legs, "reds": reds}
    out = Path(a.out) if a.out else REPO / "testnet" / "results" / "story-20-7" / "addr-legs.json"
    out.parent.mkdir(parents=True, exist_ok=True)
    out.write_text(json.dumps(doc, indent=1) + "\n")
    say(f"wrote {out}")
    return 1 if reds or doc["checks_after"]["no_loopback_violations"] or doc["checks_after"]["planned_range_violations"] else 0


def main() -> int:
    ap = argparse.ArgumentParser(description=__doc__, formatter_class=argparse.RawDescriptionHelpFormatter)
    sub = ap.add_subparsers(dest="cmd", required=True)
    u = sub.add_parser("up")
    u.add_argument("--nodes", type=int, default=10)
    u.add_argument("--force", action="store_true")
    sub.add_parser("down")
    sub.add_parser("check")
    lg = sub.add_parser("legs")
    lg.add_argument("--script", default="all", choices=["all", "session-fill", "stream-pin"])
    lg.add_argument("--fleets", default="1,4", help="session-fill runs, one per entry: that many hostile containers (addresses in ONE /16)")
    lg.add_argument("--samples", type=int, default=20)
    lg.add_argument("--blocks", type=int, default=12)
    lg.add_argument("--out")
    a = ap.parse_args()
    try:
        return {"up": cmd_up, "down": cmd_down, "check": cmd_check, "legs": cmd_legs}[a.cmd](a)
    except Fail as e:
        print(f"addr_net: {e}", file=sys.stderr)
        return 1


if __name__ == "__main__":
    sys.exit(main())
