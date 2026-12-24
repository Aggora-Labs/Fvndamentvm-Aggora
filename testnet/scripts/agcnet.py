#!/usr/bin/env python3
"""Story 4.1 private-network driver: mining, tip agreement, partition/heal, restart, orphan accounting, report.

Standard library only (Python 3.9+; the repo pins 3.13.5 in toolchain/pins.env). The shell wrappers next to it
(assert_single_tip.sh, partition_heal.sh, restart_node.sh, orphan_baseline.sh, report.sh) call this file.

What it talks to, on this machine only (D-24):
  * each agc_node's HTTP query service   GET /get_agc_tip, GET /get_agc_hash_at?height=N   (D-114: the legacy /get_tip_info,
    /get_header_by_height and /get_utxos_by_block are no longer read by this file)
  * a merge-mining proxy's monerod-style JSON-RPC   get_block_template, submit_block
  * monerod's JSON-RPC   get_info
  * each agc_node's command shell, through tmux (ban-peer, unban-all-peers, list-connections, ...)

The "miner" does no hashing: localnet fixes AGC's difficulty at 1 (RandomXM min = max = 1) and the regtest
monerod runs at fixed difficulty 1, so every nonce is a solution. What is real is everything the story is about:
the proxy embeds AGC's block hash in the Monero coinbase, monerod accepts the Monero block, and every agc_node
verifies the RandomX proof and the merge-mining data itself before it accepts the block.
"""
from __future__ import annotations

import argparse
import collections
import concurrent.futures as cf
import contextlib
import datetime
import hashlib
import http.client
import itertools
import json
import math
import os
import platform
import queue
import random
import re
import shlex
import signal
import socket
import subprocess
import sys
import threading
import time
import traceback
import urllib.error
import urllib.request
from pathlib import Path

ROOT = Path(__file__).resolve().parents[2]
RUN = Path(os.environ.get("AGC_TESTNET_RUN", ROOT / "testnet" / "run")).resolve()     # as lib.sh resolves it: a relative path means the same from any cwd
SESSION_DEFAULT = "agc-testnet"
HEX64 = re.compile(r"\b([0-9a-f]{64})\b")


sys.path.insert(0, str(Path(__file__).resolve().parent))
import hostplan  # noqa: E402  (Story 4.8 T2: the two-host plan, tunnels, clock offset)
import netcfg  # noqa: E402  (Story 26.8: which network is up, and what differs)


class Fail(Exception):
    """An assertion about the network did not hold."""


def say(msg: str) -> None:
    print(f"[{time.strftime('%H:%M:%S')}] {msg}", flush=True)


def port_listening(port: int, host: str = "127.0.0.1") -> bool:
    try:
        with socket.create_connection((host, port), timeout=0.5):
            return True
    except OSError:
        return False


# --------------------------------------------------------------------------------------------------------------
# configuration written by up.sh
# --------------------------------------------------------------------------------------------------------------
# Story 26.8: the commands of this file that work on either network. `main` sets ANY_NETWORK for them; every other `Net()` refuses TestNet.
EITHER_NETWORK = ("assert-single-tip", "mine", "status", "restart-node", "report")
ANY_NETWORK = False


class Net:
    network = "localnet"

    def __init__(self, any_network: bool = False) -> None:
        path = RUN / "testnet.json"
        if not path.exists():
            raise SystemExit(f"no private network recorded at {path}: run testnet/scripts/up.sh first")
        self.cfg = json.loads(path.read_text())
        # Story 26.8: refused by default, so a driver written for LocalNet never runs on a TestNet network by accident.
        self.network = netcfg.recorded(self.cfg)
        if self.network != "localnet" and not (any_network or ANY_NETWORK):
            raise SystemExit(netcfg.refusal(Path(sys.argv[0]).name or "this driver"))
        self.session: str = self.cfg["session"]
        self.nodes: list[dict] = self.cfg["node"]
        self.n = len(self.nodes)
        self.miners: list[int] = list(self.cfg["miners"])
        self.monerod: str = self.cfg["monerod"]["rpc"]
        self.xmr_addr: str = self.cfg["xmr_addr"]
        self.results = RUN / "results"
        self.results.mkdir(parents=True, exist_ok=True)
        # Story 4.8 T2: a two-host network (up.sh --host-plan) records its plan; the nodes on the OTHER host are reached through ssh -L tunnels this
        # object opens and closes. A one-host network has no "plan" key and none of this runs.
        self.plan: dict | None = self.cfg.get("plan")
        self.tunnels: dict[str, subprocess.Popen] = {}
        self.tunnel_of_node: dict[int, str] = {}
        if self.plan and os.environ.get("AGC_NO_TUNNELS") != "1":
            self.open_tunnels()

    # ---- two hosts (Story 4.8 T2) -------------------------------------------------------------------------------
    def host_of(self, i: int) -> str:
        """The host name node `i` runs on ("local" on a one-host network)."""
        return self.plan["node"][i]["host"] if self.plan else "local"

    def is_remote(self, i: int) -> bool:
        return bool(self.plan) and not self.plan["node"][i]["local"]

    def open_tunnels(self, spawn=None, ready=None, timeout: float = 20.0) -> None:
        """One `ssh -N -L ...` per remote host. After it, `nodes[i]["http"]` and `["grpc"]` of a remote node name the LOCAL end of its tunnel, so every
        reader of those fields reaches the right node unchanged. Fails by name when a tunnel does not open; `require_tunnel` fails a read when one drops."""
        spawn = spawn or (lambda argv: subprocess.Popen(argv, stdin=subprocess.DEVNULL, stdout=subprocess.DEVNULL, stderr=subprocess.PIPE))
        ready = ready or port_listening
        specs = hostplan.tunnel_specs(self.plan)
        for h in self.plan["hosts"]:
            mine = [sp for sp in specs if sp["host"] == h["name"]]
            if not mine:
                continue
            proc = spawn(hostplan.tunnel_argv(h, mine))
            self.tunnels[h["name"]] = proc
            for sp in mine:
                self.tunnel_of_node[sp["node"]] = h["name"]
        import atexit
        atexit.register(self.close_tunnels)
        end = time.time() + timeout
        for sp in specs:
            while not ready(sp["local_port"]):
                proc = self.tunnels[sp["host"]]
                if proc.poll() is not None:
                    raise Fail(f"tunnel to host {sp['host']} ({sp['name']}) died on start (ssh exited {proc.returncode}); is `ssh {sp['host']}` reachable without a password?")
                if time.time() > end:
                    raise Fail(f"tunnel {sp['name']} to host {sp['host']}: local port {sp['local_port']} did not open within {timeout:.0f} s")
                time.sleep(0.1)
        for sp in specs:
            node = self.nodes[sp["node"]]
            if sp["service"] == "grpc":
                node["grpc"] = sp["local_port"]
            else:
                node["http"] = f"http://127.0.0.1:{sp['local_port']}"

    def require_tunnel(self, i: int) -> None:
        """Raise by name if node `i` is remote and its tunnel's ssh has exited: a read through a dead tunnel must fail, not return 'node down' or, worse,
        whatever else now listens on that local port."""
        if not self.is_remote(i):
            return
        host = self.tunnel_of_node.get(i)
        proc = self.tunnels.get(host) if host else None
        if proc is None:
            raise Fail(f"node {i} is on host {self.host_of(i)} and no tunnel to it is open")
        if proc.poll() is not None:
            raise Fail(f"tunnel to host {host} dropped (ssh exited {proc.returncode}): node {i} cannot be read")

    def close_tunnels(self) -> None:
        for proc in self.tunnels.values():
            if proc.poll() is None:
                proc.terminate()
        for proc in self.tunnels.values():
            try:
                proc.wait(timeout=5)
            except Exception:
                proc.kill()
        self.tunnels.clear()

    def half(self, which: str) -> list[int]:
        h = self.n // 2
        return list(range(h)) if which == "a" else list(range(h, self.n))

    def miners_in(self, nodes: list[int]) -> list[int]:
        return [m for m in self.miners if m in nodes]

    def pk(self, i: int) -> str:
        return self.nodes[i]["pk"]

    def index_of_pk(self, pk: str) -> int | None:
        for nd in self.nodes:
            if nd["pk"] == pk:
                return nd["i"]
        return None


# --------------------------------------------------------------------------------------------------------------
# HTTP / JSON-RPC
# --------------------------------------------------------------------------------------------------------------
def http_get(url: str, timeout: float = 5.0) -> dict:
    with urllib.request.urlopen(url, timeout=timeout) as r:
        return json.load(r)


def http_get_agc(url: str, timeout: float = 5.0, tries: int = 8) -> dict:
    """`http_get` for the AGC routes. A node bounds its concurrent AGC reads (MAX_CONCURRENT_HTTP_CALLS, 4) and answers 429 past the
    bound, which a walk over many heights hits: back off and retry. Any other error, and a 429 on the last try, is raised."""
    for k in range(tries):
        try:
            return http_get(url, timeout=timeout)
        except urllib.error.HTTPError as e:
            if e.code != 429 or k == tries - 1:
                raise
            time.sleep(0.1 * (k + 1))
    raise AssertionError("unreachable")


def rpc(url: str, method: str, params, timeout: float = 30.0) -> dict:
    body = json.dumps({"jsonrpc": "2.0", "id": "0", "method": method, "params": params}).encode()
    req = urllib.request.Request(url + "/json_rpc", data=body, headers={"Content-Type": "application/json"})
    with urllib.request.urlopen(req, timeout=timeout) as r:
        return json.load(r)


LEGACY_FENCE = "Tari-typed audit, removed with the legacy read surface (D-114)"


class _FencedHeader(dict):
    """What `header()` returns: the fields the AGC routes serve (`hash`, `height`, and `prev` = None, because /get_agc_hash_at gives
    no parent), and a NAMED failure for any Tari-header field (`algo`, `pow_data`, `outputs`, `kernels`, `timestamp`) a caller still
    asks for, never a KeyError and never a made-up value."""
    def __missing__(self, key):
        raise Fail(f"header field {key!r}: {LEGACY_FENCE}")


def tip(net: Net, i: int) -> dict | None:
    """The node's own view of its AGC chain tip (GET /get_agc_tip), or None if it does not answer (down, restarting), is not on the
    AGC note model, or has no tip yet. `acc` is height + 1 and NOT a measurement: localnet difficulty is 1 (see the module header), so
    accumulated work is the block count, and the AGC route exposes no accumulated difficulty. `synced` is `health == "healthy"`."""
    getattr(net, "require_tunnel", lambda _i: None)(i)     # Story 4.8 T2: a dropped tunnel is a named failure, not "node down"
    try:
        d = http_get_agc(net.nodes[i]["http"] + "/get_agc_tip", timeout=3)
    except (urllib.error.URLError, OSError, ValueError, http.client.HTTPException):     # HTTPException: a node that dies mid-answer
        return None
    if not isinstance(d, dict) or not d.get("agc") or not d.get("has_tip"):
        return None
    if not isinstance(d.get("height"), int) or not d.get("hash"):        # has_tip but a truncated body: no answer, not a traceback
        return None
    return {
        "height": d["height"],
        "hash": d["hash"],
        "acc": d["height"] + 1,
        "synced": d.get("health") == "healthy",
    }


def header(net: Net, i: int, height: int) -> dict:
    """The hash at `height` (GET /get_agc_hash_at). Only `hash`, `height` and `prev` (None) are served; see `_FencedHeader`."""
    try:
        d = http_get_agc(net.nodes[i]["http"] + f"/get_agc_hash_at?height={height}", timeout=5)
    except (urllib.error.URLError, OSError, ValueError, http.client.HTTPException) as e:     # 404 above the tip, 500, a dead node
        raise Fail(f"node {i}: no AGC hash at height {height}: {e}") from e
    if not isinstance(d, dict) or not isinstance(d.get("hash"), str) or not d["hash"] or d.get("height") != height:   # "" everywhere would "agree"
        raise Fail(f"node {i}: no AGC hash at height {height} (answered {d!r:.120})")
    return _FencedHeader(hash=d["hash"], prev=None, height=d["height"])


def monero_info(net: Net) -> dict:
    return rpc(net.monerod, "get_info", {})["result"]


def tips(net: Net, nodes: list[int] | None = None) -> dict[int, dict | None]:
    nodes = list(range(net.n)) if nodes is None else nodes
    with cf.ThreadPoolExecutor(max_workers=max(1, len(nodes))) as ex:
        return dict(zip(nodes, ex.map(lambda i: tip(net, i), nodes)))


def wait_single_tip(net: Net, nodes: list[int] | None = None, timeout: float = 90.0, stable: float = 1.0):
    """Poll until every node in `nodes` reports the same tip hash and keeps doing so for `stable` seconds.
    Returns (ok, tips, seconds waited)."""
    nodes = list(range(net.n)) if nodes is None else nodes
    t0 = time.monotonic()
    same_since = None
    last = {}
    while True:
        last = tips(net, nodes)
        hashes = {t["hash"] for t in last.values() if t}
        if all(last.values()) and len(hashes) == 1:
            same_since = same_since or time.monotonic()
            if time.monotonic() - same_since >= stable:
                return True, last, time.monotonic() - t0
        else:
            same_since = None
        if time.monotonic() - t0 > timeout:
            return False, last, time.monotonic() - t0
        time.sleep(0.25)


def fmt_tips(net: Net, t: dict[int, dict | None]) -> str:
    return " ".join(f"n{i}:{v['height']}/{v['hash'][:6]}" if v else f"n{i}:DOWN" for i, v in sorted(t.items()))


def chain_agreement(net: Net, nodes: list[int] | None = None) -> dict:
    """Compare every node's header at every height 0..tip. Raises Fail on any disagreement."""
    nodes = list(range(net.n)) if nodes is None else nodes
    t = tips(net, nodes)
    if not all(t.values()):
        raise Fail(f"a node does not answer: {fmt_tips(net, t)}")
    heights = {v["height"] for v in t.values()}
    if len(heights) != 1:
        raise Fail(f"nodes are at different heights: {fmt_tips(net, t)}")
    tip_h = heights.pop()
    if len({v["hash"] for v in t.values()}) != 1:
        raise Fail(f"nodes report different tip hashes at height {tip_h}: {fmt_tips(net, t)}")

    def fetch(args):
        i, h = args
        return i, h, header(net, i, h)

    jobs = [(i, h) for i in nodes for h in range(tip_h + 1)]
    grid: dict[int, dict[int, dict]] = {h: {} for h in range(tip_h + 1)}
    with cf.ThreadPoolExecutor(max_workers=16) as ex:
        for i, h, hd in ex.map(fetch, jobs):
            grid[h][i] = hd
    bad = []
    for h in range(tip_h + 1):
        if len({hd["hash"] for hd in grid[h].values()}) != 1:
            bad.append((h, {i: hd["hash"][:10] for i, hd in grid[h].items()}))
        if h > 0 and None not in {hd.get("prev") for hd in grid[h].values()} and len({hd["prev"] for hd in grid[h].values()}) == 1:
            if next(iter(grid[h].values()))["prev"] != next(iter(grid[h - 1].values()))["hash"]:
                bad.append((h, "prev_hash does not link to the block below"))
    if bad:
        raise Fail(f"{len(bad)} height(s) disagree, first: {bad[0]}")
    canon = [next(iter(grid[h].values())) for h in range(tip_h + 1)]
    return {"tip_height": tip_h, "tip_hash": canon[-1]["hash"], "canon": canon, "nodes": len(nodes),
            "headers_compared": len(jobs)}


# --------------------------------------------------------------------------------------------------------------
# tmux: the nodes' command shells (ban-peer, list-connections, ...), start and kill
# --------------------------------------------------------------------------------------------------------------
def tmux(net: Net, *args: str, check: bool = True) -> str:
    r = subprocess.run(["tmux", *args], capture_output=True, text=True)
    if check and r.returncode != 0:
        raise Fail(f"tmux {' '.join(args)} failed: {r.stderr.strip()}")
    return r.stdout


def wtarget(net: Net, window: str) -> str:
    """The tmux target of one window of the network's session. The `=`s force an exact name match: without them tmux falls
    back to a prefix match, so with 11 or 12 nodes `node1` would name `node10` once node1's own window had closed, and a
    second network's session `agc-testnet2` could be taken for `agc-testnet`."""
    return f"={net.session}:={window}"


def pane(net: Net, window: str, lines: int = 400) -> str:
    return tmux(net, "capture-pane", "-p", "-J", "-t", wtarget(net, window), "-S", f"-{lines}", check=False)


def shell_state(text: str, network: str = "localnet") -> str:
    """What the node's tmux pane is showing: "shell" (the last marker is the `>>` prompt), "status" (the last marker
    is the status line's `State:`), or "unknown" (neither is in `text`, e.g. a burst of log lines pushed both out)."""
    ls = [line for line in text.splitlines() if line.strip()]
    last_state = max((k for k, line in enumerate(ls) if "State:" in line and network in line), default=-1)
    last_prompt = max((k for k, line in enumerate(ls) if line.startswith(">>")), default=-1)
    if last_state < 0 and last_prompt < 0:
        return "unknown"
    return "shell" if last_prompt > last_state else "status"


def in_shell(text: str, network: str = "localnet") -> bool:
    return shell_state(text, network) == "shell"


def ensure_shell(net: Net, i: int) -> None:
    w = net.nodes[i]["window"]
    network = getattr(net, "network", "localnet")
    state = shell_state(pane(net, w, 80), network)
    if state == "unknown":      # look further back before deciding
        state = shell_state(pane(net, w, 2000), network)
    if state == "shell":
        return
    if state == "unknown":      # never send Ctrl-C blind: inside the shell, Ctrl-C twice asks the node to quit
        raise Fail(f"node {i}: cannot tell whether its pane is the status view or the command shell (tmux attach -r -t {net.session}:{w})")
    tmux(net, "send-keys", "-t", wtarget(net, w), "C-c")
    for _ in range(50):
        time.sleep(0.1)
        if in_shell(pane(net, w, 80), network):
            return
    raise Fail(f"node {i}: could not reach its command shell (tmux attach -r -t {net.session}:{w})")


_tokens = itertools.count(1)


def node_cmds(net: Net, i: int, cmds: list[str], timeout: float = 30.0) -> str:
    """Run commands in node i's command shell and return what they printed.

    The output is fenced by two unknown commands carrying a unique token: the shell answers each with
    `Unknown command '<token>'...`, so the fence survives the node's log lines landing in the middle of the prompt
    line (which happens: `>> 02:50 WARN ...` before the echo of what was typed)."""
    ensure_shell(net, i)
    w = wtarget(net, net.nodes[i]["window"])
    tok = f"agcnet{os.getpid()}t{time.time_ns() % 10**9}n{next(_tokens)}"    # unique across runs: old markers may sit in the scrollback
    begin, end = f"{tok}b", f"{tok}e"
    for c in [begin] + cmds + [end]:
        tmux(net, "send-keys", "-t", w, "-l", c)
        tmux(net, "send-keys", "-t", w, "Enter")
    t0 = time.monotonic()
    while True:
        ls = pane(net, net.nodes[i]["window"], 2000).splitlines()
        b = next((k for k, line in enumerate(ls) if f"Unknown command '{begin}'" in line), None)
        e = next((k for k, line in enumerate(ls) if f"Unknown command '{end}'" in line), None)
        if b is not None and e is not None and e > b:
            body = [line for line in ls[b + 1:e] if line.strip() and not line.startswith(f">> {end}")]
            return "\n".join(body)
        if time.monotonic() - t0 > timeout:
            raise Fail(f"node {i}: no answer to {cmds!r} within {timeout:.0f}s (tmux attach -r -t {net.session}:{net.nodes[i]['window']})")
        time.sleep(0.2)


def connections(net: Net, i: int) -> list[dict]:
    out = node_cmds(net, i, ["list-connections"])
    rows = []
    for line in out.splitlines():
        m = re.search(r"\|\s*([0-9a-f]{64})\s*\|", line)
        if m and ("Inbound" in line or "Outbound" in line):
            rows.append({"pk": m.group(1), "dir": "in" if "Inbound" in line else "out", "peer": net.index_of_pk(m.group(1))})
    return rows


def node_pid(net: Net, i: int) -> int:
    out = tmux(net, "display-message", "-p", "-t", wtarget(net, net.nodes[i]["window"]), "#{pane_pid}", check=False).strip()
    if not out.isdigit():
        raise Fail(f"node {i} has no tmux window")
    return int(out)


# The stops a leg makes itself, recorded only inside `recording_stops`: liveness L4 and L6 excuse the box a peer earns for going away during one.
STOPS: list[dict] = []
RECORDING: list[str] = []


@contextlib.contextmanager
def recording_stops(label: str):
    RECORDING.append(label)
    try:
        yield
    finally:
        RECORDING.pop()


def wall_stamp() -> str:
    """Now, in the node log's own form (local time)."""
    return datetime.datetime.now().strftime("%Y-%m-%d %H:%M:%S.%f")


def node_id_of(net: Net, i: int) -> str | None:
    """Node `i`'s comms node id, the name the logs call it, from its identity file; None when it cannot be read (then nothing is excused for it)."""
    try:
        text = (Path(net.nodes[i]["dir"]) / "localnet" / "config" / "base_node_id.json").read_text()
        return json.loads("\n".join(x for x in text.splitlines() if not x.startswith("//")))["node_id"]
    except (OSError, ValueError, KeyError):
        return None


def note_stop(net: Net, i: int, at: str) -> None:
    if RECORDING:
        STOPS.append({"leg": RECORDING[-1], "node": i, "node_id": node_id_of(net, i), "stop_at": at, "start_at": None})


def note_start(i: int, at: str) -> None:
    for s in reversed(STOPS):
        if s["node"] == i and s["start_at"] is None:
            s["start_at"] = at
            return


def kill_node(net: Net, i: int) -> int:
    pid = node_pid(net, i)
    comm = Path(f"/proc/{pid}/comm").read_text().strip() if Path(f"/proc/{pid}/comm").exists() else ""
    if not comm.startswith("agc_node"):
        raise Fail(f"node {i}: pane pid {pid} is {comm!r}, not agc_node; refusing to kill it")
    note_stop(net, i, wall_stamp())
    try:
        os.kill(pid, signal.SIGKILL)
    except ProcessLookupError:
        return pid
    for _ in range(100):
        if _gone(pid):
            return pid
        time.sleep(0.1)
    raise Fail(f"node {i}: pid {pid} is still there 10 s after SIGKILL")


def _gone(pid: int) -> bool:
    """No such process, or a zombie with no thread left, waiting for tmux to reap it. The first thread of a killed node shows as a zombie while others are still
    ending, and the node holds its files until the last one has: a node started then is refused the data folder's lock and exits 114."""
    try:
        for line in Path(f"/proc/{pid}/status").read_text().splitlines():
            if line.startswith("State:"):
                return "Z" in line.split()[1] and len(os.listdir(f"/proc/{pid}/task")) <= 1
    except OSError:
        return True
    return False


def start_node(net: Net, i: int, env: dict[str, str] | None = None) -> None:
    """(Re)start node i's window. `env` is exported to the node for this start only (Story 2.10: AGC_FAILPOINT)."""
    w = net.nodes[i]["window"]
    note_start(i, wall_stamp())
    tmux(net, "kill-window", "-t", wtarget(net, w), check=False)
    prefix = "env " + " ".join(shlex.quote(f"{k}={v}") for k, v in env.items()) + " " if env else ""
    tmux(net, "new-window", "-d", "-t", f"={net.session}:", "-n", w, "exec " + prefix + "bash " + shlex.quote(f"{net.nodes[i]['dir']}/start.sh"))
    tmux(net, "pipe-pane", "-o", "-t", wtarget(net, w), "cat >> " + shlex.quote(f"{RUN}/logs/{w}.pane.log"))


def rss_mb(pid: int) -> float | None:
    try:
        for line in Path(f"/proc/{pid}/status").read_text().splitlines():
            if line.startswith("VmRSS:"):
                return int(line.split()[1]) / 1024
    except OSError:
        return None
    return None


# --------------------------------------------------------------------------------------------------------------
# merge mining through the proxy, the way xmrig does in daemon mode
# --------------------------------------------------------------------------------------------------------------
class Miner:
    def __init__(self, net: Net, node: int):
        self.net, self.node = net, node
        self.proxy = net.nodes[node]["proxy"]
        if not self.proxy:
            raise SystemExit(f"node {node} has no merge-mining proxy (up.sh --miners)")

    def template(self) -> dict:
        r = rpc(self.proxy, "get_block_template", {"wallet_address": self.net.xmr_addr, "reserve_size": 60})
        res = r.get("result")
        if not res or res.get("status") != "OK":
            raise Fail(f"miner {self.node}: get_block_template failed: {str(r)[:300]}")
        chain = res["_aux"]["chains"][0]
        return {"blob": res["blocktemplate_blob"], "monero_height": res["height"], "agc_height": chain["height"],
                "agc_reward": chain["miner_reward"], "agc_difficulty": chain["difficulty"], "t": time.monotonic()}

    def submit(self, tpl: dict, rng: random.Random) -> dict:
        blob = bytearray(bytes.fromhex(tpl["blob"]))
        blob[39:43] = rng.getrandbits(32).to_bytes(4, "little")   # any nonce is a solution at difficulty 1
        t0 = time.monotonic()
        r = rpc(self.proxy, "submit_block", [blob.hex()])
        t1 = time.monotonic()
        res = r.get("result") or {}
        chains = (res.get("_aux") or {}).get("chains") or []
        agc_hash = chains[0].get("block_hash") if chains else None
        ok = bool(agc_hash)     # accepted = the proxy reports the AGC block's hash; a reply without one is a rejection
        return {"miner": self.node, "agc_hash": agc_hash, "ok": ok,
                "monero_height": tpl["monero_height"], "agc_height": tpl["agc_height"], "reward": tpl["agc_reward"],
                "t_submit": t0, "t_done": t1, "wall": time.time(), "raw": None if ok else str(r)[:300]}

    def mine_one(self, rng: random.Random) -> dict:
        return self.submit(self.template(), rng)


def run_mining(net: Net, miners: list[int], blocks: int, interval: float, seed: int | None = None,
               stop: threading.Event | None = None, label: str = "mining",
               errors_out: list[str] | None = None, max_wall: float | None = None) -> list[dict]:
    """A Poisson block process split over `miners`: each holds a template built on its node's tip, refreshes it
    when its node's tip changes (like xmrig on a new-block notification), and submits it at exponentially
    distributed times, mean `interval` seconds for the network as a whole. A miner that finds a block on a
    template a rival's block has just made stale mines an orphan: that is where the orphan rate comes from.
    Every claimed block leaves a record, accepted or not (a submit that raised is a rejection with the error as
    its `raw`), so `len(records)` is the number of submissions made. Transient errors go to `errors_out`.
    A run that has a block count to reach (no `stop` event) gives up after `max_wall` seconds (default: five times the time the
    blocks should take, plus two minutes), so a miner whose node never answers ends the run short of its count, and the caller's
    count check fails it, instead of the run never ending."""
    if interval <= 0 or not miners:
        raise Fail("run_mining needs an interval above zero and at least one miner")
    rng0 = random.Random(seed)
    ms = [Miner(net, m) for m in miners]
    lock = threading.Lock()
    records: list[dict] = []
    claimed = [0]
    deadline = None if stop is not None else time.monotonic() + (max_wall if max_wall is not None else 5 * blocks * interval + 120)
    stop = stop or threading.Event()
    errors: list[str] = errors_out if errors_out is not None else []

    def worker(m: Miner, rng: random.Random) -> None:
        mean = interval * len(ms)
        nxt = time.monotonic() + rng.expovariate(1.0 / mean)
        tpl, tpl_tip = None, None
        while not stop.is_set() and claimed[0] < blocks:
            if deadline is not None and time.monotonic() > deadline:
                errors.append(f"miner {m.node}: gave up at the deadline with {claimed[0]} of {blocks} blocks claimed")
                return
            try:
                t = tip(net, m.node)
                if t is None:
                    time.sleep(0.2)
                    continue
                if tpl is None or t["hash"] != tpl_tip:
                    tpl, tpl_tip = m.template(), t["hash"]
                now = time.monotonic()
                if now >= nxt:
                    with lock:
                        if claimed[0] >= blocks:
                            return
                        claimed[0] += 1
                    t_sub = time.monotonic()
                    try:
                        rec = m.submit(tpl, rng)
                    except Exception as e:  # noqa: BLE001 - the claim is spent: keep a record so the count adds up
                        errors.append(f"miner {m.node}: submit: {e}")
                        rec = {"miner": m.node, "agc_hash": None, "ok": False, "monero_height": tpl["monero_height"],
                               "agc_height": tpl["agc_height"], "reward": tpl["agc_reward"], "t_submit": t_sub,
                               "t_done": time.monotonic(), "wall": time.time(), "raw": f"submit failed: {e}"[:300]}
                    rec["template_tip"] = tpl_tip
                    with lock:
                        records.append(rec)
                    tpl = None
                    nxt += rng.expovariate(1.0 / mean)     # arrivals are scheduled: a slow submit does not slow the process
                else:
                    time.sleep(min(0.03, nxt - now))
            except Exception as e:  # noqa: BLE001 - a miner that hit a transient error keeps going, but it is reported
                errors.append(f"miner {m.node}: {e}")
                tpl = None
                time.sleep(0.5)

    threads = [threading.Thread(target=worker, args=(m, random.Random(rng0.getrandbits(64))), daemon=True) for m in ms]
    t0 = time.monotonic()
    for th in threads:
        th.start()
    last = 0
    while any(th.is_alive() for th in threads):
        time.sleep(1.0)
        with lock:
            n = len(records)
        if n // 10 > last // 10:
            say(f"{label}: {n}/{blocks} blocks submitted ({n / (time.monotonic() - t0):.2f}/s)")
        last = n
    for th in threads:
        th.join()
    if errors:
        say(f"{label}: {len(errors)} miner error(s), first: {errors[0]}")
    return sorted(records, key=lambda r: r["t_submit"])


def agc_miner_bin() -> str:
    return str(Path(os.environ.get("AGC_NODE_BIN_DIR", ROOT / "node" / "target" / "release")) / "agc_miner")


def agc_miner_argv(net: Net, node: int, blocks: int, solver: list[str] | None = None) -> list[str]:
    """Story 26.8: `agc_miner` mining `blocks` blocks against `node`, on the network that is up. `solver`: the threads and mode on TestNet."""
    return [agc_miner_bin(), "--fail-fast", "--grpc", f"http://127.0.0.1:{net.nodes[node]['grpc']}", *netcfg.miner_args(net.network),
            *(solver or []), "--miner-index", str(node), "--blocks", str(blocks), "--monerod", net.monerod, "--xmr-addr", net.xmr_addr]


def miner_json(argv: list[str], timeout: float, what: str) -> dict:
    """One `agc_miner` call that prints one JSON line (`--hashrate-seconds`, `--probe`)."""
    try:
        r = subprocess.run(argv, capture_output=True, text=True, timeout=timeout)
    except subprocess.TimeoutExpired as e:
        raise Fail(f"{what}: agc_miner did not finish within {timeout:.0f} s") from e
    except OSError as e:
        raise Fail(f"agc_miner does not start: {e}") from e
    lines = [line for line in r.stdout.splitlines() if line.startswith("{")]
    if r.returncode != 0 or len(lines) != 1:
        raise Fail(f"{what}: {r.stderr.strip()[-400:]}")
    return json.loads(lines[0])


def choose_solver(threads: int | None) -> list[str]:
    """TestNet: fast mode if the memory is there beside the running nodes, else light, and say which."""
    threads = threads or netcfg.default_threads()
    need, have = netcfg.fast_mib(threads), netcfg.mem_available_mib()
    if have is not None and have >= need:
        say(f"miner: fast mode, {threads} thread(s); its dataset needs about {need} MiB ({have} MiB available)")
        return ["--threads", str(threads), "--fast"]
    say(f"miner: LIGHT mode, {threads} thread(s): fast mode needs about {need} MiB and {have if have is not None else 'an unknown number of'} MiB "
        "are available. Light mode is several times slower")
    return ["--threads", str(threads)]


def measure_rate(net: Net, solver: list[str]) -> tuple[float, float]:
    """(hashes a second, seconds to build the dataset or cache), measured on this machine now."""
    say("miner: measuring the hash rate (30 s, after the dataset or cache is built)")
    d = miner_json([agc_miner_bin(), *netcfg.miner_args(net.network), *solver, "--hashrate-seconds", "30"],
                   30 + 15 * netcfg.block_time_s(), "measuring the hash rate")
    if not d.get("hashes_per_second", 0) > 0:
        raise Fail(f"measuring the hash rate: no rate in {d}")
    return float(d["hashes_per_second"]), float(d.get("build_seconds", 0))


def next_target(net: Net, node: int) -> int:
    d = miner_json([agc_miner_bin(), "--grpc", f"http://127.0.0.1:{net.nodes[node]['grpc']}", "--network", net.network, "--probe"],
                   netcfg.block_time_s() * 2, f"asking node {node} for its target")
    if not d.get("target_difficulty", 0) > 0:
        raise Fail(f"node {node} names no target: {d}")
    return int(d["target_difficulty"])


def stop_miner(proc: subprocess.Popen) -> None:
    if proc.poll() is None:
        proc.terminate()
        try:
            proc.wait(timeout=10)
        except subprocess.TimeoutExpired:
            proc.kill()
            proc.wait()


def mine_with_agc_miner(net: Net, node: int, blocks: int, threads: int | None = None) -> list[dict]:
    """Mine `blocks` blocks with ONE miner process (fast mode builds its dataset once a process), reading its line per block as it comes.
    The process is ended on every way out: a failed block, a failed check, Ctrl-C."""
    testnet = net.network == "testnet"
    solver, rate, build, target = [], 0.0, 0.0, 0
    if testnet:
        solver = choose_solver(threads)
        rate, build = measure_rate(net, solver)
        target = next_target(net, node)

    def limit_of(k: int) -> float:
        limit = netcfg.block_limit_s(net.network, target, rate) + (build if k == 0 else 0)
        if testnet:
            say(f"block {k + 1}/{blocks}: target {target} at {rate:.0f} H/s: expect {target / rate:.0f} s, give up after {limit:.0f} s")
        return limit

    lines: queue.Queue = queue.Queue()
    errors: collections.deque = collections.deque(maxlen=20)
    try:
        proc = subprocess.Popen(agc_miner_argv(net, node, blocks, solver), stdin=subprocess.DEVNULL, stdout=subprocess.PIPE, stderr=subprocess.PIPE, text=True)
    except OSError as e:
        raise Fail(f"agc_miner does not start: {e}") from e

    def read_out() -> None:
        for line in proc.stdout:
            if line.startswith("{"):
                lines.put(line)
        lines.put(None)

    readers = [threading.Thread(target=read_out, daemon=True), threading.Thread(target=lambda: errors.extend(proc.stderr), daemon=True)]
    rows: list[dict] = []
    try:
        for t in readers:
            t.start()
        t0 = time.monotonic()
        limit = limit_of(0)
        for k in range(blocks):
            try:
                line = lines.get(timeout=max(0.0, t0 + limit - time.monotonic()))
            except queue.Empty:
                raise Fail(f"agc_miner against node {node} found no block {k + 1} of {blocks} within {limit:.0f}s") from None
            if line is None:
                readers[1].join(timeout=5)
                raise Fail(f"agc_miner against node {node} ended at block {k + 1} of {blocks}: {''.join(errors).strip()[-400:]}")
            rows.append(json.loads(line))
            say(f"block {k + 1}/{blocks}: height {rows[-1].get('height')} mined at node {node} in {time.monotonic() - t0:.0f} s")
            t0 = time.monotonic()
            if k + 1 < blocks:
                if testnet:      # the target moves from block to block
                    target = next_target(net, node)
                limit = limit_of(k + 1)
        try:
            code = proc.wait(timeout=60)
        except subprocess.TimeoutExpired as e:
            raise Fail(f"agc_miner did not end after its {blocks} block(s)") from e
        if code != 0:
            readers[1].join(timeout=5)
            raise Fail(f"agc_miner ended with status {code}: {''.join(errors).strip()[-400:]}")
    finally:
        stop_miner(proc)
    return rows


def has_proxies(net: Net) -> bool:
    """False only for a network whose record says so: what `up.sh` has written since Story 2.6x."""
    return getattr(net, "cfg", {}).get("proxies", True) is not False


def wait_for_hash(net: Net, nodes: list[int], want: str, timeout: float = 30.0) -> dict[int, float | None]:
    """Seconds until each node reports `want` as its tip (None if it never does)."""
    t0 = time.monotonic()
    out: dict[int, float | None] = {i: None for i in nodes}

    def watch(i: int) -> None:
        while time.monotonic() - t0 < timeout:
            t = tip(net, i)
            if t and t["hash"] == want:
                out[i] = time.monotonic() - t0
                return
            time.sleep(0.01)

    ths = [threading.Thread(target=watch, args=(i,), daemon=True) for i in nodes]
    for th in ths:
        th.start()
    for th in ths:
        th.join()
    return out



COIN = 10**9      # atomic units per AGC, for display only
PHASE1_MATH = ROOT / "reference" / "phase1-math"


def emission_schedule(height: int) -> list[int]:
    """The block reward of blocks 1..height, as reference/phase1-math's `block_reward` gives it (its `emission_schedule` binary).
    The harness keeps no copy of the rule: phase1-math is the one copy of the consensus arithmetic, and the node calls it too
    (NFR4). What this checks is that the nodes minted what that one copy says, block by block."""
    if height < 1:
        return []
    r = subprocess.run(["cargo", "run", "--quiet", "--release", "--locked", "--manifest-path", str(PHASE1_MATH / "Cargo.toml"),
                        "--bin", "emission_schedule", "--", str(height)], capture_output=True, text=True, timeout=600)
    if r.returncode != 0:
        raise Fail(f"reference/phase1-math emission_schedule failed (is cargo installed?): {r.stderr.strip()[-300:]}")
    out = [int(x) for x in r.stdout.split()]
    if len(out) != height:
        raise Fail(f"reference/phase1-math emission_schedule gave {len(out)} rewards for {height} blocks")
    return out


REVEALED_VALUE = (1, "RevealedValue", "revealed_value")     # RangeProofType::RevealedValue, however the node's JSON spells it


def coinbase_of(net: Net, i: int, block_hash: str, height: int) -> dict:
    """FENCED (D-114): read the outputs of a Tari-typed block through /get_utxos_by_block. Nothing on a live AGC path calls it."""
    raise Fail(f"coinbase_of (node {i}, block {height}): {LEGACY_FENCE}")


def supply_audit(net: Net, canon: list[dict], nodes: list[int] | None = None) -> dict:
    """Every node's coinbase at every canonical height must be the same output, declaring what the emission
    curve pays: so what the chain minted is the curve's total for the tip height, counted once."""
    nodes = list(range(net.n)) if nodes is None else nodes
    H = len(canon) - 1
    want = emission_schedule(H)
    jobs = [(i, h) for i in nodes for h in range(1, H + 1)]
    got: dict[int, dict[int, dict]] = {h: {} for h in range(1, H + 1)}
    with cf.ThreadPoolExecutor(max_workers=16) as ex:
        for (i, h), cb in zip(jobs, ex.map(lambda ih: coinbase_of(net, ih[0], canon[ih[1]]["hash"], ih[1]), jobs)):
            got[h][i] = cb
    for h in range(1, H + 1):
        if len({(cb["value"], cb["commitment"]) for cb in got[h].values()}) != 1:
            raise Fail(f"height {h}: nodes disagree on the coinbase output")
        v = next(iter(got[h].values()))["value"]
        if v != want[h - 1]:
            raise Fail(f"height {h}: the coinbase pays {v}, the emission curve pays {want[h - 1]}")
    return {"height": H, "minted_atomic": sum(want), "minted_agc": sum(want) / COIN, "commitments": [next(iter(got[h].values()))["commitment"] for h in range(1, H + 1)]}


def check_heal_outcome(canon: list[dict], h0: int, a_hashes: list[str], b_hashes: list[str]) -> None:
    """After the heal, on the chain every node agrees on: the winning side's blocks are the chain at heights h0+1..,
    none of the losing side's survives, and each block carries exactly one output and one kernel (a coinbase, nothing
    else: so nothing is double-counted and nothing is lost). Raises Fail otherwise."""
    for h, want in zip(range(h0 + 1, h0 + len(b_hashes) + 1), b_hashes):
        if h >= len(canon) or canon[h]["hash"] != want:
            raise Fail(f"height {h} is not the winning side's block")
    for h, lost in zip(range(h0 + 1, h0 + len(a_hashes) + 1), a_hashes):
        if h < len(canon) and canon[h]["hash"] == lost:
            raise Fail(f"the losing side's block at height {h} survived the heal")
    for hd in canon[1:]:
        if hd["outputs"] != hd["height"] or hd["kernels"] != hd["height"]:
            raise Fail(f"height {hd['height']}: {hd['outputs']} outputs / {hd['kernels']} kernels, expected exactly one coinbase each per block")


def check_accepted_at(k: int, rec: dict, expected_height: int) -> None:
    """One submission was accepted by its node and is the block at the height the network was waiting for."""
    if not rec["ok"]:
        raise Fail(f"submission {k} via miner {rec['miner']} was not accepted by its AGC node: {rec['raw']}")
    if rec["agc_height"] != expected_height:
        raise Fail(f"submission {k}: the template was for AGC height {rec['agc_height']}, expected {expected_height}")


def check_sequential_block(k: int, agc_h0: int, agc_hash: str, mo0: dict, mo1: dict, hd: dict, t1: dict) -> None:
    """The I/O matrix's first row for one one-at-a-time submission, after every node has been given time to see it: monerod's
    height went up by exactly one; the AGC block is RandomXM merge-mining whose data names the Monero block it extended
    (`mo0`'s top hash); and every node answers and has that block as its tip, at height `agc_h0 + 1`."""
    if mo1["height"] != mo0["height"] + 1:
        raise Fail(f"submission {k}: Monero height went {mo0['height']} -> {mo1['height']}, expected +1")
    if hd["algo"] != "RandomXM":
        raise Fail(f"AGC block {agc_h0 + 1} carries {hd['algo']}, not RandomXM merge-mining")
    if mo0["top_block_hash"] not in hd["pow_data"]:
        raise Fail(f"AGC block {agc_h0 + 1}'s merge-mining data does not name the Monero block it extends ({mo0['top_block_hash'][:12]})")
    silent = [i for i, v in t1.items() if not v]
    if silent:
        raise Fail(f"submission {k}: node(s) {silent} do not answer after the block")
    if {v["height"] for v in t1.values()} != {agc_h0 + 1} or {v["hash"] for v in t1.values()} != {agc_hash}:
        raise Fail(f"submission {k}: after settling, tips differ: { {i: (v['height'], v['hash'][:10]) for i, v in t1.items()} }")


def check_concurrent_phase(recs: list[dict], asked: int, monero_advance: int) -> int:
    """After concurrent mining: as many submissions as were asked for, every one accepted by its node (a refused valid block is
    a failure, not a note), and Monero advanced once per distinct Monero height that submissions were built on (two miners on
    the same Monero tip make a Monero-side alternative block, not an extension). Returns the number of distinct heights."""
    if len(recs) != asked:
        raise Fail(f"{len(recs)} concurrent submissions were made, {asked} were asked for")
    refused = [r for r in recs if not r["ok"]]
    if refused:
        raise Fail(f"{len(refused)} of {len(recs)} concurrent submissions were not accepted by their node, e.g. miner {refused[0]['miner']}: {refused[0]['raw']}")
    distinct = len({r["monero_height"] for r in recs})
    if monero_advance != distinct:
        raise Fail(f"Monero advanced {monero_advance} for {len(recs)} submissions on {distinct} distinct Monero heights: expected one block per distinct height")
    return distinct


def check_diverged(sa: dict, sb: dict, h0: int, blocks_a: int, blocks_b: int) -> None:
    """Two halves mined apart from height h0: different tips, at the heights the mining implies, and B (the side that must win) heavier."""
    if sa["hash"] == sb["hash"]:
        raise Fail("the two halves have the same tip: the partition did not partition")
    if (sa["height"], sb["height"]) != (h0 + blocks_a, h0 + blocks_b):
        raise Fail(f"expected heights {h0 + blocks_a} / {h0 + blocks_b}, got {sa['height']} / {sb['height']}")
    if not sb["acc"] > sa["acc"]:
        raise Fail(f"B is not the heavier side (acc. difficulty A {sa['acc']}, B {sb['acc']})")


def check_converged_on(final: dict, winner: dict) -> None:
    """After the heal every node is on the heavier side's tip."""
    if final["hash"] != winner["hash"] or final["height"] != winner["height"]:
        raise Fail(f"converged on {final['height']}/{final['hash'][:10]}, not on the heavier chain {winner['height']}/{winner['hash'][:10]}")


def check_rewind_evidence(reorgs: dict[int, str | None], blocks_a: int) -> None:
    """Every side-A node left a trace of dropping its own blocks (a log line or a deep `list-reorgs` row)."""
    missing = sorted(i for i, v in reorgs.items() if v is None)
    if missing:
        raise Fail(f"side-A node(s) {missing} left no trace of rewinding {blocks_a} blocks, yet ended on B's chain")


def check_came_back_at_height(victim: int, before: dict, first: dict) -> None:
    """A killed node's first answer after the restart is at least the height it had reached: it lost no committed block."""
    if first["height"] < before["height"]:
        raise Fail(f"node {victim} came back at height {first['height']} < {before['height']} it had reached: it lost blocks")


def check_restart_from_disk(victim: int, before: dict, on_disk_hash: str, canon_hash: str) -> bool:
    """The restarted node's block at the height it was killed at is the one it had then; or, if that block was a stale one (the
    final chain every node agrees on holds another block there), the final chain's block: under continuous mining the killed
    node's tip can be a block the network then orphaned, and syncing away from it is correct. Returns whether it was stale."""
    if on_disk_hash == before["hash"]:
        return False
    if canon_hash != before["hash"] and on_disk_hash == canon_hash:
        return True
    raise Fail(f"node {victim}'s block at height {before['height']} changed across the restart ({before['hash'][:10]} -> {on_disk_hash[:10]}), "
               f"and the final chain holds {canon_hash[:10]} there")


def check_missed_blocks(victim: int, before: dict, net_tip: dict) -> None:
    """While the victim was down the rest of the network mined past it: otherwise its restart had nothing to catch up on."""
    if net_tip["height"] <= before["height"]:
        raise Fail(f"the network did not advance while node {victim} was down (height {before['height']} -> {net_tip['height']}): "
                   "the background miner stalled, so rejoining was not tested")


def check_no_rejections(what: str, acct: dict) -> None:
    """A valid block refused by its own node is a failure, not a smaller denominator."""
    if acct["rejected"]:
        raise Fail(f"{what}: {acct['rejected']} of {acct['submitted']} submissions were not accepted by their node")


def new_reorg_rows(before: list[str] | None, after: list[str] | None) -> list[str] | None:
    """The `list-reorgs` rows (as `reorg_rows` gives them) that appeared between two snapshots, or None if either is missing."""
    if before is None or after is None:
        return None
    old = set(before)
    return [row for row in after if row not in old]


def conflict_window(k: int, n: int, interval: float) -> tuple[float, float | None]:
    """(stale rate, conflict window in seconds). For a Poisson block process a block is orphaned when a rival appears within a
    window w of it: rate = 1 - exp(-w / interval), so w = -interval * ln(1 - rate). The window is None when no block (or every
    block) was stale: it is then only bounded, and must not be recorded as zero."""
    p = k / n
    return p, ((-interval * math.log(1 - p)) if 0 < p < 1 else None)


def reorg_rows(list_reorgs_output: str) -> list[str]:
    """The rows of a node's `list-reorgs` table, without the running number: `new tip | prev tip | <a> added, <r> removed | time`.
    The node keeps every reorg since its database was created (keyed by the second it happened in, so two in one second
    leave one row): a count from one moment is cumulative, and only the difference between two snapshots belongs to a run.
    Story 2.13 deleted the command with the legacy db it read: a shell that does not know it is UNAVAILABLE (Fail, which
    `reorg_snapshot` records as None), never an empty table that would read as "zero tip switches"."""
    if "Unknown command 'list-reorgs'" in list_reorgs_output:
        raise Fail("list-reorgs is not served by this node (Story 2.13 deleted it with the legacy db)")
    return [line.split("|", 1)[1].strip() for line in list_reorgs_output.splitlines() if re.match(r"^\d+ \|", line)]


def deep_reorg_rows(list_reorgs_output: str, removed_at_least: int) -> list[str]:
    """The rows of a node's `list-reorgs` table (`<n> | ... | <a> added, <r> removed`) that dropped at least
    `removed_at_least` blocks: a one-block tip switch from earlier mining is not evidence of a partition's rewind."""
    rows = []
    for line in list_reorgs_output.splitlines():
        m = re.search(r"(\d+) added, (\d+) removed", line)
        if re.match(r"^\d+ \|", line) and m and int(m.group(2)) >= removed_at_least:
            rows.append(line)
    return rows


def new_deep_reorg_row(list_reorgs_output: str, before: list[str] | None, removed_at_least: int) -> str | None:
    """A `list-reorgs` row that dropped at least `removed_at_least` blocks and was not in the `before` snapshot (as `reorg_rows`
    gives it), or None. A deep row left by an earlier partition on the same network is not this run's rewind; nor is anything when
    the snapshot is missing."""
    if before is None:
        return None
    old = set(before)
    return next((row for row in deep_reorg_rows(list_reorgs_output, removed_at_least) if row.split("|", 1)[1].strip() not in old), None)


def check_orphaned_coinbases_gone(lost: set[str], final_commitments: list[str]) -> None:
    """None of the losing side's coinbase outputs is part of the final chain."""
    kept = lost & set(final_commitments)
    if kept:
        raise Fail(f"{len(kept)} coinbase output(s) of the orphaned side are part of the final chain")


def reorg_evidence(net: Net, i: int, from_height: int, to_height: int) -> str | None:
    """The node's own log line for a sync-driven reorg: `Rewinding blocks from height X to Y`."""
    log = Path(net.nodes[i]["dir"]) / getattr(net, "network", "localnet") / "log" / "base_node" / "base_layer.log"
    needle = f"Rewinding blocks from height {from_height} to {to_height}"
    try:
        for line in log.read_text(errors="replace").splitlines():
            if needle in line:
                return line.split(" [")[0]
    except OSError:
        return None
    return None



def approx_bytes(x) -> int:
    """Rough wire size of a JSON value from its field sizes: byte arrays and hex strings count as their bytes,
    integers as 8, other strings as their length. An ESTIMATE (about +-15%), used only to say how small an empty block is."""
    if isinstance(x, dict):
        return sum(approx_bytes(v) for v in x.values())
    if isinstance(x, list):
        return len(x) if x and all(isinstance(e, int) and 0 <= e < 256 for e in x) else sum(approx_bytes(e) for e in x)
    if isinstance(x, bool) or x is None:
        return 1 if isinstance(x, bool) else 0
    if isinstance(x, int):
        return 8
    if isinstance(x, str):
        return len(x) // 2 if x and len(x) % 2 == 0 and re.fullmatch(r"[0-9a-f]+", x) else len(x)
    return 0


def empty_block_estimate(net: Net) -> dict:
    """FENCED (D-114): this sized a Tari-typed block from /get_header_by_height and /get_utxos_by_block, which this file no longer
    reads. It answers `block_bytes_estimate: None` with the reason, so report.sh still gets a verdict instead of a traceback."""
    t = tip(net, 0)
    if t is None or t["height"] < 1:
        return {"block_bytes_estimate": None, "note": "no block above genesis yet: mine first"}
    return {"block_bytes_estimate": None, "note": f"header and coinbase sizes need Tari-typed reads: {LEGACY_FENCE}"}


def stale_accounting(net: Net, records: list[dict], canon: list[dict]) -> dict:
    """A submitted block is canonical iff the final chain holds its hash at its height; otherwise it is stale."""
    accepted = [r for r in records if r["ok"]]
    stale = [r for r in accepted if not (r["agc_height"] < len(canon) and canon[r["agc_height"]]["hash"] == r["agc_hash"])]
    return {"submitted": len(records), "accepted_by_a_node": len(accepted), "rejected": len(records) - len(accepted),
            "stale": len(stale), "canonical": len(accepted) - len(stale), "stale_hashes": [r["agc_hash"] for r in stale]}


def wilson(k: int, n: int, z: float = 1.96) -> tuple[float, float]:
    if n == 0:
        return (0.0, 1.0)
    p = k / n
    d = 1 + z * z / n
    c = (p + z * z / (2 * n)) / d
    h = z * math.sqrt(p * (1 - p) / n + z * z / (4 * n * n)) / d
    return (max(0.0, c - h), min(1.0, c + h))


def pct(xs: list[float], q: float) -> float:
    xs = sorted(xs)
    return xs[min(len(xs) - 1, int(round(q * (len(xs) - 1))))] if xs else float("nan")


ACCEPTANCE_NODES = 10     # Story 4.1: "a private testnet of at least 10 AGC nodes"


def floor_note(net: Net) -> str:
    return "" if net.n >= ACCEPTANCE_NODES else f"  (NOT an acceptance run: Story 4.1 needs at least {ACCEPTANCE_NODES} nodes, this network has {net.n})"


def harness_sha256() -> dict[str, str]:
    """sha256 of every script in testnet/scripts: the results were often produced by a harness that was not yet committed."""
    here = Path(__file__).resolve().parent
    return {f.name: hashlib.sha256(f.read_bytes()).hexdigest() for f in sorted(here.iterdir()) if f.suffix in (".py", ".sh")}


def save(net: Net, name: str, data: dict) -> Path:
    """Write a result. Every result carries the build record from up.sh (what binaries and tree it ran on), the command line, and
    whether the network met the story's floor of 10 nodes; a key the command set itself wins."""
    data = {"build": net.cfg.get("build"), "harness_sha256": harness_sha256(), "argv": sys.argv[1:],
            "acceptance_floor_met": net.n >= ACCEPTANCE_NODES, **data}
    stamp = time.strftime('%Y%m%dT%H%M%S')
    for k in itertools.count():       # two results of one kind in one second must not overwrite each other
        p = net.results / (f"{name}-{stamp}.json" if k == 0 else f"{name}-{stamp}-{k}.json")
        try:
            with open(p, "x") as f:
                f.write(json.dumps(data, indent=2, default=str))
            return p
        except FileExistsError:
            continue


# --------------------------------------------------------------------------------------------------------------
# commands
# --------------------------------------------------------------------------------------------------------------
def require_agreement(net: Net, what: str, nodes: list[int] | None = None, timeout: float = 90.0) -> dict:
    ok, t, waited = wait_single_tip(net, nodes, timeout=timeout)
    if not ok:
        raise Fail(f"{what}: nodes did not agree on one tip within {timeout:.0f}s: {fmt_tips(net, t)}")
    return t


def preflight(net: Net) -> None:
    t = tips(net)
    down = [i for i, v in t.items() if not v]
    if down:
        raise Fail(f"node(s) {down} do not answer on their HTTP port: is the network up? (testnet/scripts/up.sh)")
    unsynced = [i for i, v in t.items() if v and not v["synced"]]
    if unsynced:
        say(f"note: nodes {unsynced} say is_synced=false (normal at height 0, before the first block)")
    try:
        monero_info(net)
    except Exception as e:  # noqa: BLE001
        raise Fail(f"monerod does not answer at {net.monerod}: {e}") from e


def sequential_submissions(net: Net, count: int, rng: random.Random) -> dict:
    """The I/O matrix's first row, one block at a time: a merge-mined block makes BOTH chains advance, and every
    AGC node agrees on the block that did it. Returns the per-block propagation times."""
    lat_max, lat_all, rows = [], [], []
    for k in range(count):
        m = net.miners[k % len(net.miners)]
        t0 = require_agreement(net, f"before sequential block {k + 1}")
        agc_h0 = next(iter(t0.values()))["height"]
        mo0 = monero_info(net)
        rec = Miner(net, m).mine_one(rng)
        check_accepted_at(k + 1, rec, agc_h0 + 1)
        lat = wait_for_hash(net, list(range(net.n)), rec["agc_hash"], timeout=30)
        missing = [i for i, v in lat.items() if v is None]
        if missing:
            raise Fail(f"submission {k + 1}: nodes {missing} never received AGC block {rec['agc_hash'][:12]}")
        mo1 = monero_info(net)
        hd = header(net, m, agc_h0 + 1)
        t1 = tips(net)
        check_sequential_block(k + 1, agc_h0, rec["agc_hash"], mo0, mo1, hd, t1)
        vals = [v for v in lat.values() if v is not None]
        lat_max.append(max(vals))
        lat_all.extend(vals)
        rows.append({"miner": m, "agc_height": agc_h0 + 1, "monero_height": [mo0["height"], mo1["height"]],
                     "agc_hash": rec["agc_hash"], "settle_s": round(max(vals), 3), "reward": rec["reward"]})
        say(f"sequential {k + 1}/{count}: miner {m} -> AGC {agc_h0} -> {agc_h0 + 1}, Monero {mo0['height']} -> {mo1['height']}, "
            f"all {net.n} nodes on {rec['agc_hash'][:10]} after {max(vals) * 1000:.0f} ms")
    return {"blocks": rows, "settle_max_s": lat_max, "arrival_all_s": lat_all}


def cmd_assert_single_tip(a: argparse.Namespace) -> int:
    net = Net()
    preflight(net)
    res: dict = {"nodes": net.n, "miners": net.miners, "started": time.strftime("%FT%T")}
    proxies = has_proxies(net)
    if not proxies and not a.no_mine:
        raise SystemExit("this network has no merge-mining proxies (Story 2.6x): mine with testnet/scripts/mine.sh, then run this with --no-mine")
    rng = random.Random(a.seed)
    if not a.no_mine:
        say(f"phase 1: {a.sequential} sequential merge-mined submissions (one at a time, every node checked after each)")
        seq = sequential_submissions(net, a.sequential, rng)
        res["sequential"] = seq
        say(f"phase 2: {a.blocks} blocks from {len(net.miners)} concurrent miners at a mean {a.interval:g} s between blocks")
        mo0 = monero_info(net)["height"]
        errs: list[str] = []
        recs = run_mining(net, net.miners, a.blocks, a.interval, seed=a.seed, label="phase 2", errors_out=errs)
        say("mining stopped; waiting for the network to settle")
        res["monero_height_advance"] = monero_info(net)["height"] - mo0
        res["miner_errors"] = errs
        res["mining"] = [{k: v for k, v in r.items() if k not in ("raw",)} for r in recs]
        # Concurrent miners can build on the same Monero tip: the second block at a height is a Monero-side alternative,
        # not an extension. Monero must advance once per distinct height submitted on, and the AGC blocks of the
        # extra submissions are the ones that fork AGC's chain.
        distinct = check_concurrent_phase(recs, a.blocks, res["monero_height_advance"])
        res["monero_heights_submitted_on"] = distinct
        say(f"Monero advanced {res['monero_height_advance']} for {len(recs)} concurrent submissions: {len(recs) - distinct} "
            "built on a Monero tip another miner had already extended (a Monero-side alternative block, not an extension)")
    ok, t, waited = wait_single_tip(net, timeout=a.settle)
    if not ok:
        raise Fail(f"nodes did not converge on one tip within {a.settle:.0f}s of the last block: {fmt_tips(net, t)}")
    agree = chain_agreement(net)
    if agree["tip_height"] < 1:
        raise Fail("the chain is at height 0: nothing was mined, so there is nothing to assert on (drop --no-mine, or mine first)")
    canon = agree["canon"]
    res.update({"settle_after_mining_s": round(waited, 2), "tip_height": agree["tip_height"], "tip_hash": agree["tip_hash"],
                "headers_compared": agree["headers_compared"]})
    if proxies:
        for h in range(1, len(canon)):
            if canon[h]["algo"] != "RandomXM":
                raise Fail(f"height {h} is not RandomXM")
        audit = supply_audit(net, canon)
        res["supply"] = {k: v for k, v in audit.items() if k != "commitments"}
        say(f"coinbase audit: {audit['height']} canonical blocks, each node holds the same coinbase at every height, declaring the emission "
            f"curve's reward; {audit['minted_agc']:,.9f} AGC minted in total, counted once")
    else:       # the block audit read a surface the node no longer has (D-114); the same hash at every height is what is compared here
        res["supply"] = "not audited: the audit read the removed Tari surface (D-114)"
        say("hashes compared only: the coinbase audit read a surface that no longer exists (D-114), so no supply is checked here")
    if not a.no_mine:
        acct = stale_accounting(net, recs, canon)
        res["stale_accounting"] = acct
        say(f"stale blocks in phase 2: {acct['stale']} of {acct['accepted_by_a_node']} accepted "
            f"({100 * acct['stale'] / max(1, acct['accepted_by_a_node']):.1f}%)")
    p = save(net, "single_tip", res)
    say(f"PASS: all {net.n} nodes agree on tip {agree['tip_hash'][:16]} at height {agree['tip_height']}, and on the hash at every "
        f"one of the {agree['tip_height'] + 1} heights ({agree['headers_compared']} headers compared). Result: {p}{floor_note(net)}")
    return 0


def cmd_mine(a: argparse.Namespace) -> int:
    net = Net()
    preflight(net)
    miners = [int(x) for x in a.miners.split(",")] if a.miners else net.miners
    if not has_proxies(net):     # Story 26.8: up.sh starts no proxy (Story 2.6x): one miner, then every node at every height
        if not miners or not 0 <= miners[0] < net.n:
            raise SystemExit(f"--miners {a.miners}: not a node of this network (0..{net.n - 1})")
        recs = mine_with_agc_miner(net, miners[0], a.blocks, getattr(a, "threads", None))
        require_agreement(net, "after mining", timeout=netcfg.wait_s(net.network, 90.0))
        agree = chain_agreement(net)
        say(f"PASS: {len(recs)} blocks mined at node {miners[0]}; all {net.n} nodes agree at every height up to {agree['tip_height']} / {agree['tip_hash'][:12]}")
        return 0
    bad = [m for m in miners if m not in net.miners]
    if bad:
        raise SystemExit(f"--miners {bad}: not a node with a merge-mining proxy (this network's miners: {net.miners})")
    recs = run_mining(net, miners, a.blocks, a.interval, seed=a.seed)
    ok = sum(1 for r in recs if r["ok"])
    say(f"{ok}/{len(recs)} submissions accepted ({a.blocks} asked for)")
    return 0 if len(recs) == a.blocks and ok == len(recs) else 1


def cmd_status(a: argparse.Namespace) -> int:
    net = Net()
    t = tips(net)
    for i, v in t.items():
        print(f"node {i:2d}  " + (f"height {v['height']:5d}  tip {v['hash'][:16]}  synced={v['synced']}" if v else "DOWN"))
    try:
        mi = monero_info(net)
        print(f"monerod   height {mi['height']}  top {mi['top_block_hash'][:16]}  difficulty {mi['difficulty']}")
    except Exception as e:  # noqa: BLE001
        print(f"monerod   DOWN ({e})")
    return 0


BAN_SECONDS = 3600      # long enough for a run; short enough that a run that died mid-partition heals itself within the hour


def reorg_snapshot(net: Net) -> dict[int, list[str] | None]:
    """Every node's `list-reorgs` rows now (None for a node whose shell does not answer)."""
    def one(i: int):
        try:
            return reorg_rows(node_cmds(net, i, ["list-reorgs"]))
        except Fail:
            return None
    with cf.ThreadPoolExecutor(max_workers=net.n) as ex:
        return dict(zip(range(net.n), ex.map(one, range(net.n))))


def shield_cleanup() -> None:
    """Called at the start of a clean-up: a second Ctrl-C, SIGTERM or SIGHUP must not cut short the undoing of a partition or a kill."""
    for sig in (signal.SIGINT, signal.SIGTERM, signal.SIGHUP):
        signal.signal(sig, signal.SIG_IGN)


def lift_bans(net: Net) -> None:
    with cf.ThreadPoolExecutor(max_workers=net.n) as ex:
        list(ex.map(lambda i: node_cmds(net, i, ["unban-all-peers"]), range(net.n)))


def cmd_partition_heal(a: argparse.Namespace) -> int:
    net = Net()
    preflight(net)
    state = {"banned": False, "stop": threading.Event()}
    try:
        return _partition_heal(a, net, state)
    finally:
        state["stop"].set()     # the two mining threads end at their next block
        if state["banned"]:     # a Fail, an error or Ctrl-C between the bans and the heal: do not leave the network cut
            shield_cleanup()
            say("the run ended while the network was partitioned: lifting the bans")
            try:
                lift_bans(net)
            except Exception as e:  # noqa: BLE001
                say(f"WARNING: could not lift the bans ({e}); they expire in {BAN_SECONDS} s, or run testnet/scripts/up.sh again")


def _partition_heal(a: argparse.Namespace, net: Net, state: dict) -> int:
    A, B = net.half("a"), net.half("b")
    ma, mb = net.miners_in(A), net.miners_in(B)
    if not ma or not mb:
        raise SystemExit(f"each half needs a miner: halves {A} | {B}, miners {net.miners} (up.sh --miners)")
    if a.blocks_a < 1:
        raise SystemExit("--blocks-a must be at least 1: a side that mines nothing has nothing to rewind")
    if a.blocks_b <= a.blocks_a:
        raise SystemExit("--blocks-b must exceed --blocks-a: the point is that one side is heavier")
    rng = random.Random(a.seed)
    res: dict = {"halves": {"a": A, "b": B}, "miners": {"a": ma[0], "b": mb[0]}, "started": time.strftime("%FT%T")}

    say("step 0: the network starts in agreement")
    require_agreement(net, "before the partition")
    base = chain_agreement(net)
    h0 = base["tip_height"]
    res["fork_point"] = {"height": h0, "hash": base["tip_hash"]}

    reorgs_before = reorg_snapshot(net)     # list-reorgs is cumulative: only rows new since here can show this run's rewind
    say(f"step 1: partition {A} | {B} by banning every cross-half peer on both sides")
    t0 = time.monotonic()
    state["banned"] = True
    with cf.ThreadPoolExecutor(max_workers=net.n) as ex:
        list(ex.map(lambda i: node_cmds(net, i, [f"ban-peer {net.pk(j)} {BAN_SECONDS}" for j in (B if i in A else A)]), range(net.n)))
    deadline = time.monotonic() + 60
    while True:
        with cf.ThreadPoolExecutor(max_workers=net.n) as ex:
            conns = dict(zip(range(net.n), ex.map(lambda i: connections(net, i), range(net.n))))
        cross = [(i, c["peer"]) for i, cs in conns.items() for c in cs if c["peer"] is not None and ((i in A) != (c["peer"] in A))]
        if not cross:
            break
        if time.monotonic() > deadline:
            raise Fail(f"cross-half connections survived the bans: {cross[:6]}")
        time.sleep(1)
    res["partition_established_s"] = round(time.monotonic() - t0, 1)
    res["connections_during_partition"] = {i: sorted(c["peer"] for c in cs if c["peer"] is not None) for i, cs in conns.items()}
    say(f"  no cross-half connection left ({res['partition_established_s']} s); connections inside the halves: "
        + ", ".join(f"n{i}={len(cs)}" for i, cs in sorted(conns.items())))

    say(f"step 2: mine both halves apart: {a.blocks_a} blocks on A (miner {ma[0]}), {a.blocks_b} on B (miner {mb[0]}), at the same time")
    out: dict = {}

    def mine_half(name: str, miner: int, blocks: int) -> None:
        recs = []
        m = Miner(net, miner)
        for _ in range(blocks):
            if state["stop"].is_set():
                return
            r = m.mine_one(rng)
            if not r["ok"]:
                raise Fail(f"half {name}: a submission was rejected: {r['raw']}")
            recs.append(r)
            time.sleep(a.gap)
        out[name] = recs

    ths = [threading.Thread(target=lambda: out.__setitem__("err_a", _guard(mine_half, "a", ma[0], a.blocks_a)), daemon=True),
           threading.Thread(target=lambda: out.__setitem__("err_b", _guard(mine_half, "b", mb[0], a.blocks_b)), daemon=True)]
    for th in ths:
        th.start()
    for th in ths:
        th.join()
    for k in ("err_a", "err_b"):
        if out.get(k):
            raise Fail(out[k])
    ta = require_agreement(net, "half A", A, timeout=60)
    tb = require_agreement(net, "half B", B, timeout=60)
    sa, sb = next(iter(ta.values())), next(iter(tb.values()))
    check_diverged(sa, sb, h0, a.blocks_a, a.blocks_b)
    res["diverged"] = {"a": {"height": sa["height"], "hash": sa["hash"], "acc": sa["acc"]},
                       "b": {"height": sb["height"], "hash": sb["hash"], "acc": sb["acc"]}}
    a_hashes = [r["agc_hash"] for r in out["a"]]
    b_hashes = [r["agc_hash"] for r in out["b"]]
    a_coinbases = [coinbase_of(net, A[0], hsh, h0 + 1 + k) for k, hsh in enumerate(a_hashes)]
    say(f"  diverged: A at {sa['height']} ({sa['hash'][:10]}, weight {sa['acc']}) | B at {sb['height']} ({sb['hash'][:10]}, weight {sb['acc']}): B is heavier")

    say("step 3: heal: lift every ban")
    t_heal = time.monotonic()
    lift_bans(net)
    state["banned"] = False
    dialled = False
    deadline = t_heal + a.heal_timeout
    while True:
        ok, t, _ = wait_single_tip(net, timeout=5, stable=1.0)
        if ok:
            break
        if time.monotonic() - t_heal > a.dial_after and not dialled:
            say(f"  {a.dial_after:.0f} s and still split: dialling across the cut")
            for i in A[:2]:
                for j in B[:2]:
                    node_cmds(net, i, [f"dial-peer {net.pk(j)}"])
            dialled = True
        if time.monotonic() > deadline:
            raise Fail(f"no convergence {a.heal_timeout:.0f}s after healing: {fmt_tips(net, t)}")
    res["heal_to_convergence_s"] = round(time.monotonic() - t_heal, 1)
    res["dialled_across_the_cut"] = dialled
    final = next(iter(t.values()))
    check_converged_on(final, sb)
    say(f"  every node is on B's tip {final['hash'][:10]} at height {final['height']}, {res['heal_to_convergence_s']} s after the bans were lifted"
        + (" (after a manual dial)" if dialled else " (by themselves: the DHT re-connected the halves)"))

    say("step 4: nothing double-counted, nothing lost")
    agree = chain_agreement(net)
    canon = agree["canon"]
    check_heal_outcome(canon, h0, a_hashes, b_hashes)
    audit = supply_audit(net, canon)
    lost = {cb["commitment"] for cb in a_coinbases}
    check_orphaned_coinbases_gone(lost, audit["commitments"])
    res["supply"] = {k: v for k, v in audit.items() if k != "commitments"}
    say(f"  coinbase audit over all {net.n} nodes: {audit['height']} canonical coinbases, each worth the emission curve's reward, "
        f"{audit['minted_agc']:,.9f} AGC minted; the {len(lost)} coinbases of the orphaned side appear nowhere in the final chain")
    tip_hd = canon[-1]
    with cf.ThreadPoolExecutor(max_workers=net.n) as ex:
        per_node = list(ex.map(lambda i: header(net, i, tip_hd["height"]), range(net.n)))
    if len({(x["hash"], x["outputs"], x["kernels"]) for x in per_node}) != 1:
        raise Fail("nodes disagree on the tip's output/kernel counts")
    minted = sum(r["reward"] for r in out["b"])
    res["state_at_tip"] = {"outputs": tip_hd["outputs"], "kernels": tip_hd["kernels"], "height": tip_hd["height"],
                           "winning_side_rewards_atomic": minted, "losing_side_blocks": a.blocks_a}
    say(f"  the tip commits {tip_hd['outputs']} outputs and {tip_hd['kernels']} kernels for height {tip_hd['height']}: "
        f"one coinbase per canonical block, none of the {a.blocks_a} orphaned blocks' coinbases survive")
    reorgs = {}
    for i in A:
        at = reorg_evidence(net, i, sa["height"], h0)
        if at is None and reorgs_before[i] is not None:
            row = new_deep_reorg_row(node_cmds(net, i, ["list-reorgs"]), reorgs_before[i], a.blocks_a)
            at = f"list-reorgs: {row}" if row else None
        reorgs[i] = at
    res["reorg_evidence_side_a"] = reorgs
    check_rewind_evidence(reorgs, a.blocks_a)
    say(f"  every side-A node's log shows it rewinding {a.blocks_a} blocks (height {sa['height']} back to {h0}) and taking B's chain")

    say("step 5: the healed network keeps working: 5 more merge-mined blocks, one tip")
    seq = sequential_submissions(net, 5, rng)
    res["after_heal"] = seq
    p = save(net, "partition_heal", res)
    say(f"PASS: partition healed onto the heavier chain (fork at {h0}, A {a.blocks_a} blocks vs B {a.blocks_b}). Result: {p}{floor_note(net)}")
    return 0


def _guard(fn, *args):
    try:
        fn(*args)
        return None
    except Exception as e:  # noqa: BLE001 - repr, not str: an exception with no text must still be a failure (a falsy result is "no error")
        return repr(e)


def live_tip(net: Net, nodes: list[int]) -> dict | None:
    """The highest tip among the nodes that answer, or None if none does."""
    live = [v for v in tips(net, nodes).values() if v]
    return max(live, key=lambda v: v["height"]) if live else None


def cmd_restart_node(a: argparse.Namespace) -> int:
    net = Net()
    preflight(net)
    candidates = [i for i in range(net.n) if i not in net.miners]
    victim = a.node if a.node is not None else (max(candidates) if candidates else None)
    if victim is None:
        raise SystemExit("every node hosts a miner: nothing to kill (the test keeps mining while the victim is down)")
    if not 0 <= victim < net.n:
        raise SystemExit(f"node {victim} does not exist (0..{net.n - 1})")
    if victim in net.miners:
        raise SystemExit(f"node {victim} hosts a miner: pick another (the test keeps mining while it is down)")
    state: dict = {"stop": threading.Event(), "down": False}
    try:
        if not has_proxies(net):
            return _restart_node_agc_miner(a, net, victim, state)
        return _restart_node(a, net, victim, state)
    finally:
        state["stop"].set()
        if state["down"]:       # the run ended between the kill and the restart: leave the network whole
            shield_cleanup()
            if tip(net, victim) is not None:      # `down` is set before the kill: a kill that was refused left the node running
                say(f"node {victim} still answers: it was not taken down, nothing to restart")
            else:
                say(f"the run ended while node {victim} was down: restarting it")
                try:
                    start_node(net, victim)
                except Exception as e:  # noqa: BLE001
                    say(f"WARNING: could not restart node {victim} ({e}); run testnet/scripts/up.sh again")


def _restart_node_agc_miner(a: argparse.Namespace, net: Net, victim: int, state: dict) -> int:
    """Story 26.8: the restart check without proxies (both networks): kill, mine while the node is down, restart, rejoin."""
    others = [i for i in range(net.n) if i != victim]
    settle = netcfg.wait_s(net.network, a.settle)
    require_agreement(net, "before the kill", timeout=settle)
    before = tip(net, victim)
    if before is None:
        raise Fail(f"node {victim} does not answer before the kill")
    say(f"killing node {victim} at height {before['height']}")
    state["down"] = True
    kill_node(net, victim)
    mine_with_agc_miner(net, net.miners[0], a.while_down, getattr(a, "threads", None))
    require_agreement(net, "the others while the victim is down", others, timeout=settle)
    net_tip = live_tip(net, others)
    if net_tip is None:
        raise Fail("no other node answers while the victim is down")
    check_missed_blocks(victim, before, net_tip)
    t0 = time.monotonic()
    start_node(net, victim)
    state["down"] = False
    back = netcfg.wait_s(net.network, 120.0)
    first = None
    while first is None:
        first = tip(net, victim)
        if first is None:
            if time.monotonic() - t0 > back:
                raise Fail(f"node {victim} did not answer on HTTP within {back:.0f} s of the restart")
            time.sleep(0.2)
    check_came_back_at_height(victim, before, first)
    require_agreement(net, "after the restart", timeout=netcfg.wait_s(net.network, a.rejoin_timeout))
    agree = chain_agreement(net)
    p = save(net, "restart", {"victim": victim, "network": net.network, "killed_at": before, "height_from_disk": first,
                              "blocks_missed": net_tip["height"] - before["height"], "final_height": agree["tip_height"], "final_tip": agree["tip_hash"]})
    say(f"PASS: node {victim} was killed at height {before['height']}, came back from disk at {first['height']}, and all {net.n} nodes "
        f"agree on height {agree['tip_height']} / {agree['tip_hash'][:12]}. Result: {p}{floor_note(net)}")
    return 0


def _restart_node(a: argparse.Namespace, net: Net, victim: int, state: dict) -> int:
    others = [i for i in range(net.n) if i != victim]
    res: dict = {"victim": victim, "started": time.strftime("%FT%T")}
    require_agreement(net, "before the kill")

    say(f"mining continuously ({a.interval:g} s mean) while node {victim} is killed and restarted")
    stop = state["stop"]
    holder: dict = {}
    errs: list[str] = []
    miners = [m for m in net.miners]
    th = threading.Thread(target=lambda: holder.__setitem__("recs", run_mining(net, miners, 10_000, a.interval, seed=a.seed, stop=stop, label="background",
                                                                               errors_out=errs)),
                          daemon=True)
    th.start()
    time.sleep(a.before)
    before = tip(net, victim)
    if before is None:
        raise Fail(f"node {victim} does not answer before the kill")
    state["down"] = True
    pid = kill_node(net, victim)
    say(f"  SIGKILL node {victim} (pid {pid}) at its height {before['height']} ({before['hash'][:10]})")
    res["killed_at"] = before
    time.sleep(a.down)
    net_tip = live_tip(net, others)
    if net_tip is None:
        raise Fail("no other node answers while the victim is down")
    res["network_tip_while_down"] = net_tip
    check_missed_blocks(victim, before, net_tip)
    say(f"  the other {len(others)} nodes reached height {net_tip['height']} while it was down ({net_tip['height'] - before['height']} blocks missed)")

    t_restart = time.monotonic()
    start_node(net, victim)
    state["down"] = False
    first = None
    while first is None:
        first = tip(net, victim)
        if first is None:
            if time.monotonic() - t_restart > 120:
                raise Fail(f"node {victim} did not answer on HTTP within 120 s of the restart")
            time.sleep(0.2)
    res["height_from_disk"] = first
    res["http_back_s"] = round(time.monotonic() - t_restart, 1)
    check_came_back_at_height(victim, before, first)
    # its block at the kill height, read as early as possible: the first answer itself when it is still at that height
    on_disk_hash = first["hash"] if first["height"] == before["height"] else header(net, victim, before["height"])["hash"]
    say(f"  restarted: HTTP up after {res['http_back_s']} s at height {first['height']} straight from disk")

    ok = False
    t_rejoin = time.monotonic()
    while time.monotonic() - t_rejoin < a.rejoin_timeout:
        t = tip(net, victim)
        cur = live_tip(net, others)
        if t and cur and t["hash"] == cur["hash"]:
            ok = True
            break
        time.sleep(0.5)
    res["rejoin_s"] = round(time.monotonic() - t_rejoin, 1)
    if not ok:
        raise Fail(f"node {victim} did not reach the network tip within {a.rejoin_timeout:.0f}s of restarting")
    say(f"  node {victim} caught up to the live tip {res['rejoin_s']} s after its HTTP port came back")
    time.sleep(a.after)
    stop.set()
    th.join(timeout=60)
    if th.is_alive() or "recs" not in holder:
        raise Fail("the background miner did not finish cleanly: its blocks cannot be accounted for")
    require_agreement(net, "after the restart", timeout=a.settle)
    agree = chain_agreement(net)
    res.update({"final_tip": agree["tip_hash"], "final_height": agree["tip_height"], "headers_compared": agree["headers_compared"]})
    res["killed_tip_was_stale"] = check_restart_from_disk(victim, before, on_disk_hash, agree["canon"][before["height"]]["hash"])
    say(f"  its block at {before['height']} after the restart: " + ("the final chain's (the block it was killed on went stale, and it synced away from it)"
                                                                   if res["killed_tip_was_stale"] else "unchanged"))
    acct = stale_accounting(net, holder["recs"], agree["canon"])
    res["stale_accounting"] = {k: v for k, v in acct.items() if k != "stale_hashes"}
    res["miner_errors"] = errs
    check_no_rejections("background mining during the restart", acct)
    p = save(net, "restart", res)
    say(f"PASS: node {victim} was killed at height {before['height']}, came back from disk at {first['height']}, and all {net.n} nodes "
        f"agree on height {agree['tip_height']} / {agree['tip_hash'][:12]}. Result: {p}{floor_note(net)}")
    return 0


BASELINE_MIN_BLOCKS = 300     # the size of the recorded baselines (docs/operations/private-testnet.md 5.4): a shorter run is an exercise, not a baseline


def baseline_problems(acct: dict, clock_jump_s: float, miner_errors: list[str] | None = None, blocks: int = BASELINE_MIN_BLOCKS) -> list[str]:
    """Why a finished orphan-baseline run must not be recorded as the baseline (empty: it may). A refused submission would leave
    the denominator silently; a wall clock that ran ahead of the monotonic one means the machine suspended with the nodes frozen;
    a miner error (a failed template fetch or tip poll) stalled that miner and distorted the arrival process the rate is read from;
    a run shorter than the recorded baselines is not comparable with them."""
    out = []
    if blocks < BASELINE_MIN_BLOCKS:
        out.append(f"{blocks} blocks is fewer than the {BASELINE_MIN_BLOCKS} of a baseline")
    if miner_errors:
        out.append(f"{len(miner_errors)} miner error(s), first: {miner_errors[0]}")
    if acct["rejected"]:
        out.append(f"{acct['rejected']} of {acct['submitted']} submissions were not accepted by their node")
    if abs(clock_jump_s) > 3:
        out.append(f"the wall clock moved {clock_jump_s} s more than the monotonic clock: the machine suspended or its clock was set")
    return out


def cmd_orphan_baseline(a: argparse.Namespace) -> int:
    net = Net()
    preflight(net)
    require_agreement(net, "before the baseline run")
    say("warm-up: 3 sequential blocks, so every node has built its RandomX cache before anything is measured")
    sequential_submissions(net, 3, random.Random(a.seed))
    reorgs_before = reorg_snapshot(net)     # list-reorgs is cumulative since the node's database was made: keep only this run's rows
    load0 = os.getloadavg()
    started = time.strftime("%FT%T")
    wall0, mono0 = time.time(), time.monotonic()
    say(f"orphan baseline: {a.blocks} blocks, {len(net.miners)} miners on nodes {net.miners}, mean {a.interval:g} s between blocks")
    t0 = time.monotonic()
    errs: list[str] = []
    recs = run_mining(net, net.miners, a.blocks, a.interval, seed=a.seed, label="baseline", errors_out=errs)
    wall = time.monotonic() - t0
    if len(recs) != a.blocks:       # the denominator of the rate: a run that lost blocks is not a baseline
        raise Fail(f"{len(recs)} submissions were made, {a.blocks} were asked for")
    ok, t, _ = wait_single_tip(net, timeout=a.settle)
    if not ok:
        raise Fail(f"nodes did not settle after the run: {fmt_tips(net, t)}")
    agree = chain_agreement(net)
    acct = stale_accounting(net, recs, agree["canon"])
    n, k = acct["accepted_by_a_node"], acct["stale"]
    if n < 2:
        raise Fail(f"only {n} accepted block(s): no rate or window can be computed")
    lo, hi = wilson(k, n)
    ts = [r["t_submit"] for r in recs if r["ok"]]
    eff_interval = (max(ts) - min(ts)) / (len(ts) - 1)   # first to last submission
    # Rate = 1 - exp(-window / interval) for a Poisson block process: the transferable quantity is the window.
    p, window = conflict_window(k, n, eff_interval)
    window_upper = (-eff_interval * math.log(1 - hi)) if hi < 1 else None    # the window at the interval's upper bound
    reorgs_after = reorg_snapshot(net)
    reorg_depths: dict[int, list[str]] = {}
    reorg_unavailable: list[int] = []
    for i in range(net.n):     # each node's own record of the times it switched tips (track_reorgs = true), rows new since the warm-up
        if reorgs_before[i] is None or reorgs_after[i] is None:
            reorg_depths[i] = []
            reorg_unavailable.append(i)
            say(f"WARNING: node {i}'s tip-switch record is unavailable: the total below leaves it out")
            continue
        new = new_reorg_rows(reorgs_before[i], reorgs_after[i])
        reorg_depths[i] = [m.group(0) for row in new for m in [re.search(r"\d+ added, \d+ removed", row)] if m]
    res = {"seed": a.seed, "blocks_requested": a.blocks, "interval_s": a.interval, "effective_interval_s": round(eff_interval, 3),
           "miner_errors": errs, "reorg_records_unavailable_for": reorg_unavailable,
           "miners": net.miners, "wall_s": round(wall, 1),
           "tip_height": agree["tip_height"], "stale_accounting": {kk: v for kk, v in acct.items() if kk != "stale_hashes"},
           "stale_rate": p, "stale_rate_95ci": [lo, hi], "conflict_window_s": window, "conflict_window_upper_s": window_upper,
           "projected_stale_rate_at_120s": (1 - math.exp(-window / 120.0)) if window is not None else None,
           "projected_stale_rate_at_60s": (1 - math.exp(-window / 60.0)) if window is not None else None,  # Story 1.25: the target
           "loadavg_start": load0, "loadavg_end": os.getloadavg(),
           "submit_to_done_s": {"p50": pct([r["t_done"] - r["t_submit"] for r in recs], .5), "p95": pct([r["t_done"] - r["t_submit"] for r in recs], .95)},
           "reorgs_recorded_per_node": {i: len(d) for i, d in reorg_depths.items()},
           "tip_switches_all_nodes": sorted(x for d in reorg_depths.values() for x in d), "started": started,
           "wall_clock_minus_monotonic_s": round((time.time() - wall0) - (time.monotonic() - mono0), 2)}
    problems = baseline_problems(acct, res["wall_clock_minus_monotonic_s"], errs, a.blocks)
    if problems:
        res["not_a_baseline"] = problems      # latest_baseline (report.sh) skips it
    path = save(net, "orphan_baseline", res)
    if problems:
        raise Fail(f"not a baseline ({'; '.join(problems)}); the result is kept for diagnosis and marked: {path}")
    say(f"stale (orphaned) blocks: {k} of {n} accepted = {100 * p:.2f}% (95% CI {100 * lo:.2f}-{100 * hi:.2f}%), "
        f"mean {eff_interval:.2f} s between blocks achieved (asked for {a.interval:g} s)")
    if window is None:
        bound = f"a window of at most {window_upper * 1000:.0f} ms" if window_upper is not None else "no bound on the window"
        say(f"  => {k} of {n} blocks were stale, so no conflict window can be computed; the 95% upper bound on the stale rate is {100 * hi:.2f}% ({bound})")
    else:
        say(f"  => conflict window {window * 1000:.0f} ms (rate = 1 - exp(-window/interval)), i.e. ~{100 * res['projected_stale_rate_at_120s']:.3f}% at the 120 s target")
    hist = {x: sum(1 for d in reorg_depths.values() for y in d if y == x) for x in sorted({y for d in reorg_depths.values() for y in d})}
    say(f"  the {net.n} nodes recorded {sum(len(d) for d in reorg_depths.values())} new tip switches in this run ({hist or 'none'}; "
        "a lower bound: a node's table has one row a second)")
    say(f"  load average {load0[0]:.1f} at the start, {os.getloadavg()[0]:.1f} at the end. Result: {path}")
    return 0


# --------------------------------------------------------------------------------------------------------------
# the report: topology, link speeds, machine size
# --------------------------------------------------------------------------------------------------------------
def loopback_link() -> dict:
    """TCP over 127.0.0.1: throughput of one stream and the round trip of one byte. This is the only 'link' a
    single-machine network has (D-24 item 3): it proves agreement, not propagation."""
    srv = socket.socket()
    srv.settimeout(30)      # no socket waits forever: a stuck peer must fail the report, not hang it
    srv.bind(("127.0.0.1", 0))
    srv.listen(1)
    port = srv.getsockname()[1]
    total = 512 * 1024 * 1024
    rtts: list[float] = []

    def serve() -> None:
        c, _ = srv.accept()
        c.settimeout(30)
        got = 0
        while got < total:
            b = c.recv(1 << 20)
            if not b:
                break
            got += len(b)
        c.sendall(b"k")
        for _ in range(2000):
            b = c.recv(1)
            if not b:
                break
            c.sendall(b)
        c.close()

    th = threading.Thread(target=serve, daemon=True)
    th.start()
    cl = socket.create_connection(("127.0.0.1", port), timeout=30)
    cl.setsockopt(socket.IPPROTO_TCP, socket.TCP_NODELAY, 1)
    chunk = b"\0" * (1 << 20)
    t0 = time.monotonic()
    for _ in range(total // len(chunk)):
        cl.sendall(chunk)
    cl.recv(1)
    secs = time.monotonic() - t0
    for _ in range(2000):
        s = time.monotonic()
        cl.sendall(b"x")
        cl.recv(1)
        rtts.append(time.monotonic() - s)
    cl.close()
    th.join(timeout=5)
    srv.close()
    return {"throughput_gbit_s": round(total * 8 / secs / 1e9, 1), "rtt_p50_us": round(pct(rtts, .5) * 1e6, 1),
            "rtt_p99_us": round(pct(rtts, .99) * 1e6, 1)}


def machine() -> dict:
    cpu = next((ln.split(":", 1)[1].strip() for ln in Path("/proc/cpuinfo").read_text().splitlines() if ln.startswith("model name")), "?")
    mem = {ln.split(":")[0]: int(ln.split()[1]) for ln in Path("/proc/meminfo").read_text().splitlines()
           if ln.split(":")[0] in ("MemTotal", "MemAvailable")}
    st = os.statvfs(RUN if RUN.exists() else ROOT)
    return {"cpu": cpu, "logical_cpus": os.cpu_count(), "mem_total_gb": round(mem.get("MemTotal", 0) / 1048576, 1),
            "mem_available_gb_now": round(mem.get("MemAvailable", 0) / 1048576, 1), "disk_free_gb": round(st.f_bavail * st.f_frsize / 1e9, 1),
            "kernel": platform.release(), "loadavg": os.getloadavg(), "python": platform.python_version()}


def latest_baseline(net: Net) -> dict | None:
    """The newest orphan baseline recorded since this network came up (its result file is newer than testnet.json), or None:
    the report then holds topology, link speed, machine size and the orphan rate together (the story's fourth criterion)."""
    up = (RUN / "testnet.json").stat().st_mtime
    files = sorted((f for f in net.results.glob("orphan_baseline-*.json") if f.stat().st_mtime >= up), key=lambda f: f.stat().st_mtime)
    usable = []
    for f in files:
        try:
            d = json.loads(f.read_text())
            d["stale_accounting"]["accepted_by_a_node"], d["stale_accounting"]["stale"]     # noqa: B018 - the keys the report reads
        except (OSError, ValueError, KeyError, TypeError):
            continue        # a truncated or foreign file is not a baseline; the report must still be written
        if "not_a_baseline" not in d:
            usable.append((f, d))
    if not usable:
        return None
    f, d = usable[-1]
    return {"file": f.name, "blocks": d.get("blocks_requested"), "seed": d.get("seed"),
            "accepted": d["stale_accounting"]["accepted_by_a_node"], "stale": d["stale_accounting"]["stale"],
            "stale_rate": d["stale_rate"], "stale_rate_95ci": d["stale_rate_95ci"],
            "effective_interval_s": d.get("effective_interval_s"), "conflict_window_s": d.get("conflict_window_s")}


def cmd_report(a: argparse.Namespace) -> int:
    net = Net()
    preflight(net)
    with cf.ThreadPoolExecutor(max_workers=net.n) as ex:
        conns = dict(zip(range(net.n), ex.map(lambda i: connections(net, i), range(net.n))))
    edges = {tuple(sorted((i, c["peer"]))) for i, cs in conns.items() for c in cs if c["peer"] is not None}
    deg = {i: len({c["peer"] for c in cs if c["peer"] is not None}) for i, cs in conns.items()}
    procs = {}
    for w in ["monerod"] + [f"node{i}" for i in range(net.n)] + [f"proxy{m}" for m in net.miners]:
        out = tmux(net, "display-message", "-p", "-t", wtarget(net, w), "#{pane_pid}", check=False).strip()
        procs[w] = round(rss_mb(int(out)) or 0) if out.isdigit() else None
    ver = {}
    node_bin = (net.cfg.get("build") or {}).get("agc_node_bin") or str(ROOT / "node/target/release/agc_node")    # the binary up.sh started
    for name, cmd in (("agc_node", [node_bin, "--version"]),
                      ("monerod", [net.cfg["monerod"]["bin"], "--version"])):
        try:
            ver[name] = subprocess.run(cmd, capture_output=True, text=True, timeout=20).stdout.strip().splitlines()[0]
        except Exception:  # noqa: BLE001
            ver[name] = "?"
    link = loopback_link()
    rep = {"topology": {"nodes": net.n, "topology_option": net.cfg["topology"], "monerod_nodes": 1, "miners_at_nodes": net.miners,
                        "edges": sorted(edges), "degree": deg, "edge_count": len(edges),
                        "degree_min": min(deg.values()), "degree_max": max(deg.values()),
                        "degree_mean": round(sum(deg.values()) / len(deg), 2)},
           "link": {**link, "emulation": "none (no tc netem: it needs root, and D-24 item 3 says loopback proves agreement, not propagation)"},
           "machine": machine(), "rss_mb": procs, "versions": ver, "build": net.cfg.get("build"),
           "empty_block": empty_block_estimate(net), "orphan_baseline": latest_baseline(net),
           "ports": {"base": net.cfg["base_port"], "monerod_rpc": net.monerod}}
    p = save(net, "report", rep)
    t = rep["topology"]
    print(f"topology  : {t['nodes']} agc_node ({net.network}) + 1 monerod regtest (fixed difficulty 1); miners named: {net.miners}")
    print(f"            connections seen from the nodes' own shells: {t['edge_count']} links, degree min/mean/max = "
          f"{t['degree_min']}/{t['degree_mean']}/{t['degree_max']}  ({t['topology_option']}: {'each node talks to its pinned neighbours alone' if net.network == 'testnet' else "every node seeds from node 0, Tari's DHT does the rest"})")
    print(f"link      : loopback TCP {link['throughput_gbit_s']} Gbit/s single stream, RTT p50 {link['rtt_p50_us']} us / p99 {link['rtt_p99_us']} us; no emulated link")
    m = rep["machine"]
    print(f"machine   : {m['cpu']}, {m['logical_cpus']} logical CPUs, {m['mem_total_gb']} GB RAM ({m['mem_available_gb_now']} GB available now), "
          f"{m['disk_free_gb']} GB disk free, load {m['loadavg'][0]:.1f}")
    eb = rep["empty_block"]
    if eb["block_bytes_estimate"] is None:
        print(f"blocks    : {eb['note']}")
    else:
        print(f"blocks    : coinbase only, ~{eb['block_bytes_estimate']} B (estimate: header {eb['header_bytes']} B of which the Monero proof {eb['pow_data_bytes']} B, "
              f"coinbase output {eb['coinbase_output_bytes']} B, kernel ~{eb['kernel_bytes_assumed']} B)")
    ob = rep["orphan_baseline"]
    if ob is None:
        print("orphans   : no baseline recorded on this network yet (testnet/scripts/orphan_baseline.sh, then report.sh again)")
    else:
        print(f"orphans   : {ob['stale']} of {ob['accepted']} stale = {100 * ob['stale_rate']:.2f}% (95% CI {100 * ob['stale_rate_95ci'][0]:.2f}-"
              f"{100 * ob['stale_rate_95ci'][1]:.2f}%), mean {ob['effective_interval_s']} s between blocks, conflict window "
              f"{'-' if ob['conflict_window_s'] is None else format(ob['conflict_window_s'] * 1000, '.0f') + ' ms'} ({ob['file']})")
    print(f"processes : RSS MB {procs}")
    print(f"versions  : {ver}")
    print(f"build     : {rep['build'] or 'not recorded (this network was started by an older up.sh)'}")
    print(f"saved     : {p}")
    return 0


# --------------------------------------------------------------------------------------------------------------
# clock offset between hosts (Story 4.8 T2)
# --------------------------------------------------------------------------------------------------------------
def control_ssh_options(sock: Path) -> list[str]:
    """DW-1033: the ssh options of ONE persistent connection (ControlMaster) whose socket is `sock`; every sample then rides it (RTT about 20 ms,
    not the 300+ ms of a new connection per sample). `ControlPersist=60` lets the master outlive the last sample briefly; `clock_offset` closes it."""
    return ["-o", "BatchMode=yes", "-o", "ConnectTimeout=10", "-o", "ControlMaster=auto", "-o", f"ControlPath={sock}", "-o", "ControlPersist=60"]


def clock_offset(ssh_host: str, n: int = 20, run=subprocess.run, now=time.time, sock: Path | None = None) -> dict:
    """Cristian's estimate of (remote clock - local clock) over `n` ssh round trips to `ssh_host`: offset, bound, the round trips (hostplan.cristian).
    DW-1033: all round trips share one ControlMaster connection (socket `sock`, default under the run dir), opened by a warm-up that is NOT a sample
    and closed afterwards."""
    if sock is None:
        sock = RUN / f"co-{os.getpid()}.sock"
        if len(str(sock)) > 100:      # a unix socket path holds about 108 bytes; a deep run dir falls back to the temp dir
            import tempfile
            sock = Path(tempfile.gettempdir()) / f"agc-co-{os.getpid()}.sock"
    opts = control_ssh_options(sock)
    samples = []
    try:
        w = run(["ssh", *opts, ssh_host, "true"], capture_output=True, text=True, timeout=30)      # opens the master; its connect cost is not a sample
        if w.returncode != 0:
            raise Fail(f"clock offset: `ssh {ssh_host} true` failed ({w.returncode}): {w.stderr.strip()}")
        for _ in range(n):
            t0 = now()
            r = run(["ssh", *opts, ssh_host, "date +%s.%N"], capture_output=True, text=True, timeout=30)
            t1 = now()
            if r.returncode != 0:
                raise Fail(f"clock offset: `ssh {ssh_host} date` failed ({r.returncode}): {r.stderr.strip()}")
            try:
                samples.append((t0, float(r.stdout.strip()), t1))
            except ValueError as e:
                raise Fail(f"clock offset: `ssh {ssh_host} date +%s.%N` answered {r.stdout.strip()!r}") from e
    finally:
        try:
            run(["ssh", "-o", f"ControlPath={sock}", "-O", "exit", ssh_host], capture_output=True, text=True, timeout=10)
        except Exception:      # noqa: BLE001  (best effort: ControlPersist would end it anyway)
            pass
    return hostplan.cristian(samples)


def cmd_clock_offset(a: argparse.Namespace) -> int:
    net = Net()
    if not net.plan:
        raise Fail("clock-offset: this network is on one host (no --host-plan): there is no second clock")
    out = {"taken": time.strftime("%Y-%m-%dT%H:%M:%S%z"), "samples_each": a.samples, "hosts": {}}
    for h in net.plan["hosts"]:
        if h["local"]:
            continue
        out["hosts"][h["name"]] = clock_offset(h["ssh"], a.samples)
        r = out["hosts"][h["name"]]
        say(f"clock offset {h['name']} - local: {r['offset_s'] * 1000:+.2f} ms +/- {r['bound_s'] * 1000:.2f} ms (best round trip {r['rtt_min_s'] * 1000:.2f} ms, {r['samples']} samples)")
    path = net.results / f"clock-offset-{time.strftime('%Y%m%d-%H%M%S')}.json"
    path.write_text(json.dumps(out, indent=1) + "\n")
    say(f"recorded {path}")
    return 0


def pos_float(text: str) -> float:
    v = float(text)
    if not v > 0:
        raise argparse.ArgumentTypeError("must be above zero")
    return v


def main() -> int:
    ap = argparse.ArgumentParser(description=__doc__, formatter_class=argparse.RawDescriptionHelpFormatter)
    sub = ap.add_subparsers(dest="cmd", required=True)
    p = sub.add_parser("assert-single-tip", help="mine, then assert every node agrees at every height")
    p.add_argument("--sequential", type=int, default=10, help="one-at-a-time submissions checked on every node (default 10)")
    p.add_argument("--blocks", type=int, default=40, help="blocks from concurrent miners (default 40)")
    p.add_argument("--interval", type=pos_float, default=2.0, help="mean seconds between blocks, whole network (default 2)")
    p.add_argument("--settle", type=float, default=90.0, help="seconds allowed for the network to settle after mining")
    p.add_argument("--no-mine", action="store_true", help="only assert on the chain as it is")
    p.add_argument("--seed", type=int, default=41)
    p.set_defaults(fn=cmd_assert_single_tip)
    p = sub.add_parser("mine", help="just mine")
    p.add_argument("--blocks", type=int, default=10)
    p.add_argument("--interval", type=pos_float, default=2.0)
    p.add_argument("--miners", default="")
    p.add_argument("--threads", type=int, default=None, help="testnet: the miner's threads (default: one a physical core)")
    p.add_argument("--seed", type=int, default=None)
    p.set_defaults(fn=cmd_mine)
    p = sub.add_parser("status")
    p.set_defaults(fn=cmd_status)
    p = sub.add_parser("partition-heal", help="split into two halves, mine apart, heal, assert the heavier chain wins")
    p.add_argument("--blocks-a", type=int, default=8)
    p.add_argument("--blocks-b", type=int, default=14)
    p.add_argument("--gap", type=float, default=0.5, help="seconds between a half's blocks")
    p.add_argument("--dial-after", type=float, default=100.0,
                   help="if the halves have not found each other by themselves after this many seconds, dial across the cut")
    p.add_argument("--heal-timeout", type=float, default=300.0)
    p.add_argument("--seed", type=int, default=42)
    p.set_defaults(fn=cmd_partition_heal)
    p = sub.add_parser("restart-node", help="SIGKILL a node mid-run, restart it, assert it rejoins on the same tip")
    p.add_argument("--node", type=int, default=None, help="default: the highest-numbered node without a miner")
    p.add_argument("--interval", type=pos_float, default=2.0)
    p.add_argument("--before", type=float, default=10.0, help="seconds of mining before the kill")
    p.add_argument("--down", type=float, default=25.0, help="seconds the node stays down")
    p.add_argument("--after", type=float, default=10.0, help="seconds of mining after it caught up")
    p.add_argument("--rejoin-timeout", type=float, default=120.0)
    p.add_argument("--threads", type=int, default=None, help="testnet: the miner's threads (default: one a physical core)")
    p.add_argument("--while-down", type=int, default=3, help="without proxies: blocks mined while the node is down (default 3)")
    p.add_argument("--settle", type=float, default=90.0)
    p.add_argument("--seed", type=int, default=43)
    p.set_defaults(fn=cmd_restart_node)
    p = sub.add_parser("orphan-baseline", help="orphan (stale block) rate at the current, small block size")
    p.add_argument("--blocks", type=int, default=300)
    p.add_argument("--interval", type=pos_float, default=2.0)
    p.add_argument("--settle", type=float, default=90.0)
    p.add_argument("--seed", type=int, default=44)
    p.set_defaults(fn=cmd_orphan_baseline)
    p = sub.add_parser("clock-offset", help="Story 4.8: Cristian's offset (and its bound) between this host and each remote host of a --host-plan network")
    p.add_argument("--samples", type=int, default=20, help="ssh round trips per host (default 20)")
    p.set_defaults(fn=cmd_clock_offset)
    p = sub.add_parser("report", help="topology, link speed, machine size")
    p.set_defaults(fn=cmd_report)
    a = ap.parse_args()
    global ANY_NETWORK
    ANY_NETWORK = a.cmd in EITHER_NETWORK

    def terminate(signum, frame):     # SIGTERM / SIGHUP end a run the way Ctrl-C does: the clean-up in `finally` (bans lifted,
        raise KeyboardInterrupt        # a killed node restarted) runs, instead of the process just stopping
    signal.signal(signal.SIGTERM, terminate)
    signal.signal(signal.SIGHUP, terminate)
    try:
        return a.fn(a)
    except Fail as e:
        print(f"\nFAIL: {e}", file=sys.stderr)
        return 1
    except KeyboardInterrupt:
        return 130
    except Exception as e:  # noqa: BLE001 - an error nobody foresaw (a node that stops answering mid-check) is a failed run with a verdict line
        traceback.print_exc()
        print(f"\nFAIL: unexpected {type(e).__name__}: {e}", file=sys.stderr)
        return 1


if __name__ == "__main__":
    sys.exit(main())
