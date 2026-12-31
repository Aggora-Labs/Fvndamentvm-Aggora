#!/usr/bin/env python3
"""Story 25.8: how long one node answers nobody while it switches to a longer chain.

LocalNet on loopback, two nodes. Node 0 is the node under measurement; node 1 only makes the other branch.

  1. both nodes share a short chain, then ban each other;
  2. node 0 mines `--depth` blocks, node 1 mines `--depth + --extra` blocks (back-dated stamps, difficulty 1, coinbase only);
  3. the probes start, the bans are lifted and node 0 dials node 1: node 0 has to replace its own `depth` blocks;
  4. every `--probe-interval` seconds node 0 is asked three things, each with its own timeout: its tip over HTTP, its tip over gRPC
     (both read the chain) and its version over gRPC (reads no chain: does the process answer at all?).

`deaf_s` is the longest interval in which NEITHER tip question was answered. A refusal ("busy", HTTP 429) is not an answer. The depth
is read from node 0's own log. A run that did not switch at least `--depth` blocks is NOT RUN and writes no result.

    testnet/scripts/silent_switch.py                       # 1,420 blocks; result in testnet/results/story-25-8/
    testnet/scripts/silent_switch.py --depth 40 --out /tmp/x.json

Needs release builds of agc_node and agc_miner (AGC_NODE_BIN_DIR), tmux, jq and curl. It runs its own tmux session
(`agc-silent-switch`) and state directory, and stops both however it ends; only SIGKILL leaves them
(then: AGC_TESTNET_SESSION=agc-silent-switch testnet/scripts/down.sh). Standard library only.
"""
from __future__ import annotations

import argparse
import datetime
import hashlib
import json
import os
import re
import shutil
import signal
import subprocess
import sys
import tempfile
import threading
import time
import urllib.error
import urllib.request
from pathlib import Path

ROOT = Path(__file__).resolve().parents[2]
SCRIPTS = ROOT / "testnet" / "scripts"
RESULTS = ROOT / "testnet" / "results" / "story-25-8"
DEFAULT_DEPTH = 1_420
CHAIN_PROBES = ("http_tip", "grpc_tip")          # both wait for the chain model
CONTROL_PROBE = "grpc_version"                   # reads no chain
SPACING = "spacing:60"                           # back-dated stamps: LocalNet's genesis is in the past, so these never reach the clock


class NotRun(Exception):
    """The measurement did not happen. Never a result."""


class Stopped(BaseException):
    """A signal asked the run to end."""


def say(msg: str) -> None:
    print(f"[{time.strftime('%H:%M:%S')}] {msg}", flush=True)


# ---- pure rules (tested without a node) -----------------------------------------------------------------------------------

def longest_gap(answers: list[float], start: float, end: float) -> tuple[float, float, float]:
    """(seconds, from, to) of the longest interval of [start, end] with no answer. The edges count: no answer at all is end - start."""
    if end < start:
        raise ValueError("the window ends before it starts")
    points = [start, *sorted(t for t in answers if start <= t <= end), end]
    return max(((b - a, a, b) for a, b in zip(points, points[1:])), key=lambda g: g[0])


def gaps_over(answers: list[float], start: float, end: float, limit: float) -> list[tuple[float, float]]:
    """(from, seconds) of every interval of the window longer than `limit`, in order."""
    points = [start, *sorted(t for t in answers if start <= t <= end), end]
    return [(a, b - a) for a, b in zip(points, points[1:]) if b - a > limit]


def not_run_reason(planned: int, switch: dict | None, reached_tip: bool, answered_before: bool) -> str | None:
    """Why this run is no result, or None. `switch` is what node 0's log says (`read_switch`)."""
    if not reached_tip:
        return "node 0 did not reach the longer chain's tip"
    if not answered_before:
        return "a probe got no answer before the switch began, so a silence means nothing"
    if switch is None:
        return "node 0's log names no reorganisation, so the depth switched is unknown"
    if switch["depth"] < planned:
        return f"node 0 switched {switch['depth']} blocks, fewer than the {planned} planned"
    if switch["payments"] != 0:
        return f"the blocks were not coinbase only ({switch['payments']} payments)"
    return None


TIP_LINE = re.compile(r"^(\S+ \S+) .*?AGC_BLOCK_TIP height=(\d+) hash=([0-9a-f]{64}) bytes=(\d+) payments=(\d+|\?) source=(\w+)", re.M)
REORG_LINE = re.compile(r"applied (\d+) block\(s\) in a reorg from height (\d+); our tip is now (\d+)")


def read_switch(log: str, other_log: str = "") -> dict | None:
    """What the node's own log says of its ONE reorganisation: depth = the tip it held just before the switch minus the fork height
    it names. Payments are counted on every tip line of both nodes (`other_log` is the node that mined the longer branch).
    None if the log holds no reorg line, no tip line of the switch, more than one reorg, or an unread payment count."""
    reorgs = REORG_LINE.findall(log)
    tips = [m.groups() for m in TIP_LINE.finditer(log)]
    at = [k for k, t in enumerate(tips) if t[5] == "reorg"]
    counts = [t[4] for t in tips] + [m[5] for m in TIP_LINE.finditer(other_log)]
    if len(reorgs) != 1 or len(at) != 1 or at[0] == 0 or "?" in counts:
        return None
    applied, fork, new_tip = (int(x) for x in reorgs[0])
    old_tip = int(tips[at[0] - 1][1])
    switched = tips[at[0]]
    if int(switched[1]) != new_tip:
        return None
    return {"fork_height": fork, "old_tip": old_tip, "new_tip": new_tip, "depth": old_tip - fork, "blocks_applied": applied,
            "new_tip_hash": switched[2], "payments": sum(int(n) for n in counts), "switched_at": switched[0]}


# The node logs no line for each block it switches. Its first step of a switch that it does log is opening its sync session with the peer.
SYNC_LINE = re.compile(r"^(\S+ \S+) .*?Attempting to establish RPC protocol `t/agcsync/1`", re.M)


def sync_to_tip_s(network_log: str, before_dial: str, switched_at: str) -> float | None:
    """Seconds from the first sync session opened after the dial to the new tip, both by the node's own log stamps. `before_dial` is the
    same log as it was before the dial: its sessions are not this switch's. None when the log names no new session before the tip."""
    old = set(SYNC_LINE.findall(before_dial))
    new = [t for t in SYNC_LINE.findall(network_log) if t not in old and t <= switched_at]
    if not new:
        return None
    first, last = (datetime.datetime.fromisoformat(t[:26]) for t in (min(new), switched_at))
    return round((last - first).total_seconds(), 2)


def guarded(body, teardown):
    """Run `body()`, then `teardown()` however it ended: a return, an error, Ctrl-C, SIGTERM or SIGHUP. A second signal during the
    teardown is ignored, so it finishes."""
    signals = (signal.SIGINT, signal.SIGTERM, signal.SIGHUP)

    def stop(signum, _frame):
        raise Stopped(signal.Signals(signum).name)

    old = {s: signal.signal(s, stop) for s in signals}
    try:
        return body()
    finally:
        for s in signals:
            signal.signal(s, signal.SIG_IGN)
        try:
            teardown()
        finally:
            for s, handler in old.items():
                signal.signal(s, handler)


# ---- probes ---------------------------------------------------------------------------------------------------------------

def http_tip_probe(url: str, timeout: float) -> tuple[str, str | None]:
    """("answered", tip hash) | ("busy" | "timeout" | "error", None)."""
    try:
        with urllib.request.urlopen(url + "/get_agc_tip", timeout=timeout) as r:
            d = json.load(r)
    except urllib.error.HTTPError as e:
        return ("busy" if e.code == 429 else "error"), None
    except (TimeoutError, urllib.error.URLError, OSError, ValueError) as e:
        return ("timeout" if "timed out" in str(e) else "error"), None
    return ("answered", d["hash"]) if d.get("has_tip") and d.get("hash") else ("error", None)


def grpc_probe(port: int, method: str, timeout: float, scratch: Path) -> tuple[str, None]:
    """One unary gRPC call with an empty request, by curl (the standard library has no HTTP/2)."""
    head = scratch / f"{method}.head"
    head.unlink(missing_ok=True)
    r = subprocess.run(["curl", "-s", "-m", str(timeout), "--http2-prior-knowledge", "-H", "content-type: application/grpc", "-H", "te: trailers",
                        "--data-binary", "@-", "-D", str(head), "-o", os.devnull, f"http://127.0.0.1:{port}/tari.rpc.BaseNode/{method}"],
                       input=bytes(5), capture_output=True)
    if r.returncode == 28:
        return "timeout", None
    status = re.findall(r"(?im)^grpc-status:\s*(\d+)", head.read_text(encoding="latin-1")) if r.returncode == 0 and head.exists() else []
    if status and status[-1] == "0":
        return "answered", None
    return ("busy" if status and status[-1] == "8" else "error"), None


class Prober(threading.Thread):
    """Asks one question every `interval` seconds, one at a time; each row is (finished at, outcome, value)."""

    def __init__(self, ask, interval: float, stop: threading.Event) -> None:
        super().__init__(daemon=True)
        self.ask, self.interval, self.halt, self.rows = ask, interval, stop, []

    def run(self) -> None:
        while not self.halt.is_set():
            sent = time.monotonic()
            try:
                outcome, value = self.ask()
            except Exception:  # noqa: BLE001 - a probe that breaks is a question not answered
                outcome, value = "error", None
            self.rows.append((time.monotonic(), outcome, value))
            self.halt.wait(max(0.0, sent + self.interval - time.monotonic()))

    def answers(self) -> list[float]:
        return [t for t, outcome, _ in list(self.rows) if outcome == "answered"]

    def counts(self) -> dict[str, int]:
        out = {k: 0 for k in ("answered", "busy", "timeout", "error")}
        for _, outcome, _ in list(self.rows):
            out[outcome] += 1
        return out


# ---- the run --------------------------------------------------------------------------------------------------------------

class Run:
    def __init__(self, a: argparse.Namespace) -> None:
        self.a = a
        self.miners: list[subprocess.Popen] = []
        self.stop = threading.Event()
        self.probers: dict[str, Prober] = {}
        self.up: subprocess.Popen | None = None
        self.started = False
        self.scratch = Path(tempfile.mkdtemp(prefix="agc-silent-"))
        self.run_dir = Path(os.environ["AGC_TESTNET_RUN"])

    def teardown(self) -> None:
        self.stop.set()
        for p in [*self.miners, *([self.up] if self.up else [])]:
            if p.poll() is None:
                try:
                    os.killpg(p.pid, signal.SIGTERM)
                    p.wait(timeout=30)
                except (ProcessLookupError, subprocess.TimeoutExpired):
                    p.kill()
        if self.started:
            say("stopping the nodes")
            subprocess.run([str(SCRIPTS / "down.sh")], start_new_session=True, check=False)
        shutil.rmtree(self.scratch, ignore_errors=True)

    def miner(self, node: int, blocks: int) -> subprocess.Popen:
        binary = Path(os.environ.get("AGC_NODE_BIN_DIR", ROOT / "node" / "target" / "release")) / "agc_miner"
        argv = [str(binary), "--fail-fast", "--grpc", f"http://127.0.0.1:{self.net.nodes[node]['grpc']}", "--miner-index", str(node),
                "--blocks", str(blocks), "--stamp", SPACING]
        with open(self.run_dir / f"miner{node}.out", "w") as out, open(self.run_dir / f"miner{node}.err", "w") as err:
            p = subprocess.Popen(argv, stdin=subprocess.DEVNULL, stdout=out, stderr=err, start_new_session=True)
        self.miners.append(p)
        return p

    def mine(self, plan: dict[int, int]) -> None:
        """`{node: blocks}`, all at once; fails if a miner fails or none of them finds a block for five minutes."""
        procs = {i: self.miner(i, n) for i, n in plan.items()}
        last, at, said = -1, time.monotonic(), time.monotonic()
        while True:
            codes = {i: p.poll() for i, p in procs.items()}
            done = {i: (self.run_dir / f"miner{i}.out").read_text().count("\n") for i in plan}
            for i, code in codes.items():
                if code not in (None, 0):
                    raise NotRun(f"the miner of node {i} ended with status {code}: {(self.run_dir / f'miner{i}.err').read_text()[-300:]}")
            if all(code == 0 for code in codes.values()):
                return
            if sum(done.values()) != last:
                last, at = sum(done.values()), time.monotonic()
            if time.monotonic() - at > 300:
                raise NotRun(f"no block in 300 s ({done} of {plan} mined)")
            if time.monotonic() - said > 60:
                say(f"  mined {done} of {plan}")
                said = time.monotonic()
            time.sleep(0.5)

    def wait(self, what: str, ready, timeout: float):
        end = time.monotonic() + timeout
        while time.monotonic() < end:
            value = ready()
            if value:
                return value
            time.sleep(0.2)
        raise NotRun(f"{what} did not happen within {timeout:.0f} s")

    def node_log(self, i: int, name: str = "base_layer") -> str:
        folder = Path(self.net.nodes[i]["dir"]) / "localnet" / "log" / "base_node"
        rolled = sorted(folder.glob(f"{name}.*.log"), key=lambda p: int(p.name.split(".")[1]), reverse=True)      # oldest first
        return "".join(p.read_text(errors="replace") for p in [*rolled, folder / f"{name}.log"] if p.exists())

    def body(self) -> dict:
        a = self.a
        if subprocess.run(["tmux", "has-session", "-t", f"={os.environ['AGC_TESTNET_SESSION']}"], capture_output=True).returncode == 0:
            raise NotRun(f"a tmux session {os.environ['AGC_TESTNET_SESSION']} is running already: another measurement, or one that was killed")
        self.started = True      # from here the session is this run's, and teardown stops it
        self.up = subprocess.Popen([str(SCRIPTS / "up.sh"), "--nodes", "2", "--miners", "0,1", "--base-port", str(a.base_port)], start_new_session=True)
        if self.up.wait() != 0:
            raise NotRun("up.sh did not bring the two nodes up")
        sys.path.insert(0, str(SCRIPTS))
        import agcnet as A      # reads AGC_TESTNET_RUN, set by main()
        self.net = net = A.Net()

        def tip(i: int, height: int):
            t = A.tip(net, i)
            return t if t and t["height"] == height else None

        say(f"a common chain of {a.common} blocks")
        self.mine({0: a.common})
        self.wait("node 1 reaching the common tip", lambda: tip(1, a.common), 180)
        say("the two nodes ban each other")
        A.node_cmds(net, 0, [f"ban-peer {net.pk(1)} 86400"])
        A.node_cmds(net, 1, [f"ban-peer {net.pk(0)} 86400"])
        self.wait("the two nodes parting", lambda: not A.connections(net, 0) and not A.connections(net, 1), 60)

        say(f"node 0 mines {a.depth} blocks of its own, node 1 mines {a.depth + a.extra}")
        t0 = time.monotonic()
        self.mine({0: a.depth, 1: a.depth + a.extra})
        mining_s = time.monotonic() - t0
        old = self.wait("node 0 holding its own branch", lambda: tip(0, a.common + a.depth), 120)
        new = self.wait("node 1 holding the longer branch", lambda: tip(1, a.common + a.depth + a.extra), 120)
        say(f"mined in {mining_s:.0f} s; node 0 at {old['height']}, node 1 at {new['height']}")
        pid = A.node_pid(net, 0)

        http, grpc = net.nodes[0]["http"], net.nodes[0]["grpc"]
        asks = {"http_tip": lambda: http_tip_probe(http, a.probe_timeout),
                "grpc_tip": lambda: grpc_probe(grpc, "GetAgcTip", a.probe_timeout, self.scratch),
                "grpc_version": lambda: grpc_probe(grpc, "GetVersion", a.probe_timeout, self.scratch)}
        self.probers = {k: Prober(ask, a.probe_interval, self.stop) for k, ask in asks.items()}
        for p in self.probers.values():
            p.start()
        self.wait("a first answer to every probe", lambda: all(p.answers() for p in self.probers.values()), 60)
        start = max(p.answers()[0] for p in self.probers.values())
        time.sleep(a.settle)

        say("the bans are lifted and node 0 dials node 1")
        A.node_cmds(net, 1, ["unban-all-peers"])
        network_before = self.node_log(0, "network")
        dialled = time.monotonic()
        A.node_cmds(net, 0, ["unban-all-peers", f"add-peer {net.pk(1)} /ip4/127.0.0.1/tcp/{net.nodes[1]['p2p']}", f"dial-peer {net.pk(1)}"])

        def switched():
            if not A._gone(pid):
                return next((t for t, outcome, h in list(self.probers["http_tip"].rows) if outcome == "answered" and h == new["hash"]), None)
            raise NotRun("node 0's process ended during the switch")

        at_tip = self.wait("node 0 reaching the longer chain's tip", switched, a.switch_timeout)
        say(f"node 0 is on the new tip {at_tip - dialled:.1f} s after the dial")
        time.sleep(a.tail)
        end = time.monotonic()
        self.stop.set()
        for p in self.probers.values():
            p.join(timeout=a.probe_timeout + 5)

        # the node writes its reorg line when the sync round ends, a moment after the tip moves
        try:
            switch = self.wait("the reorg line", lambda: read_switch(self.node_log(0), self.node_log(1)), 60)
        except NotRun:
            switch = None
        chain = sorted(t for k in CHAIN_PROBES for t in self.probers[k].answers())
        before = all(any(t < dialled for t in p.answers()) for p in self.probers.values())
        reason = not_run_reason(a.depth, switch, switch is None or switch["new_tip_hash"] == new["hash"], before)
        if reason:
            raise NotRun(reason)

        def gap(answers: list[float]) -> float:
            return round(longest_gap(answers, start, end)[0], 2)

        deaf, deaf_from, _ = longest_gap(chain, start, end)
        return {
            "story": "25.8",
            "verdict": "measured",
            "deaf_s": round(deaf, 2),
            "deaf_from_dial_s": round(deaf_from - dialled, 2),
            "what_deaf_s_is": "the longest interval in which neither the HTTP tip query nor the gRPC tip call was answered",
            "dial_to_new_tip_s": round(at_tip - dialled, 2),
            "sync_start_to_new_tip_s": sync_to_tip_s(self.node_log(0, "network"), network_before, switch["switched_at"]),
            "switch": {k: v for k, v in switch.items() if k not in ("new_tip_hash", "switched_at")},
            "depth_planned": a.depth,
            "block_contents": "coinbase only: no payment in any block",
            "per_probe_longest_gap_s": {k: gap(p.answers()) for k, p in self.probers.items()},
            "normal_gap_before_dial_s": round(longest_gap(chain, start, max(start, dialled))[0], 2),
            "silences_over_2s": [{"from_dial_s": round(t - dialled, 2), "s": round(s, 2)} for t, s in gaps_over(chain, start, end, 2.0)],
            "probe_counts": {k: p.counts() for k, p in self.probers.items()},
            "probe_interval_s": a.probe_interval,
            "probe_timeout_s": a.probe_timeout,
            "mining_s": round(mining_s, 1),
            "network": "LocalNet, two nodes on one machine over loopback, difficulty 1; node 1 idles while node 0 switches",
            "cores": os.cpu_count(),
            "build": {"repo_head": net.cfg["build"]["repo_head"], "node_tree_uncommitted_files": net.cfg["build"]["node_tree_uncommitted_files"],
                      "agc_node_sha256": net.cfg["build"]["agc_node_sha256"]},
            "script_sha256": hashlib.sha256(Path(__file__).read_bytes()).hexdigest(),
            "finished_utc": time.strftime("%Y-%m-%dT%H:%M:%SZ", time.gmtime()),
        }


def parse(argv: list[str] | None) -> argparse.Namespace:
    ap = argparse.ArgumentParser(description=__doc__, formatter_class=argparse.RawDescriptionHelpFormatter)
    ap.add_argument("--depth", type=int, default=DEFAULT_DEPTH, help="blocks node 0 has to replace (default %(default)s)")
    ap.add_argument("--extra", type=int, default=5, help="how much longer the other branch is (default %(default)s)")
    ap.add_argument("--common", type=int, default=10, help="blocks both branches share (default %(default)s)")
    ap.add_argument("--probe-interval", type=float, default=0.5)
    ap.add_argument("--probe-timeout", type=float, default=5.0)
    ap.add_argument("--settle", type=float, default=5.0, help="seconds of probing before the dial")
    ap.add_argument("--tail", type=float, default=15.0, help="seconds of probing after the new tip")
    ap.add_argument("--switch-timeout", type=float, default=1800.0)
    ap.add_argument("--base-port", type=int, default=28700)
    ap.add_argument("--out", type=Path, help="result file (default testnet/results/story-25-8/switch-<depth>.json)")
    a = ap.parse_args(argv)
    if a.depth < 1 or a.extra < 1 or a.common < 1:
        ap.error("--depth, --extra and --common must be at least 1")
    return a


def depth_problem(depth: int, extra: int, cap: int) -> str | None:
    """Why this switch cannot be measured, or None. `cap` is the node's `MAX_BRANCH_LEN`."""
    if depth + extra > cap:
        return f"--depth + --extra must be at most {cap}: a longer branch is judged by its first {cap} blocks alone"
    return None


def branch_cap() -> int:
    """The most blocks the node judges as one branch, read from the node that is about to be measured."""
    sys.path.insert(0, str(SCRIPTS))
    import liveness      # reads AGC_TESTNET_RUN through agcnet, set by main()
    node = Path(os.environ.get("AGC_NODE_BIN_DIR", ROOT / "node" / "target" / "release")) / "agc_node"
    return liveness.node_constants(node)["MAX_BRANCH_LEN"]


def main(argv: list[str] | None = None) -> int:
    a = parse(argv)
    os.environ.setdefault("AGC_TESTNET_SESSION", "agc-silent-switch")
    os.environ["AGC_LOG_SESSIONS"] = "1"      # `SYNC_LINE` is one of the lines the shipped log leaves out
    os.environ["AGC_TESTNET_RUN"] = str(Path(os.environ.get("AGC_TESTNET_RUN", ROOT / "testnet" / "run" / "silent-switch")).resolve())
    out = a.out or RESULTS / f"switch-{a.depth}.json"
    try:
        problem = depth_problem(a.depth, a.extra, branch_cap())
    except Exception as e:  # noqa: BLE001 - without the node's own figure nothing is measured
        problem = f"the node's branch cap could not be read: {e}"
    if problem:
        say(f"NOT RUN: {problem}")
        return 2
    run = Run(a)
    try:
        result = guarded(run.body, run.teardown)
    except Stopped as e:
        say(f"NOT RUN: stopped by {e}")
        return 130
    except Exception as e:  # noqa: BLE001 - whatever stopped it, it is no result
        say(f"NOT RUN: {e if isinstance(e, NotRun) else repr(e)}")
        return 2
    out.parent.mkdir(parents=True, exist_ok=True)
    out.write_text(json.dumps(result, indent=2) + "\n")
    say(f"deaf_s {result['deaf_s']} over {result['switch']['depth']} blocks switched, {result['cores']} cores: {out}")
    return 0


if __name__ == "__main__":
    sys.exit(main())
