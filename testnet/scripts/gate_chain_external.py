#!/usr/bin/env python3
"""Story 27.6: the gate-chaining leg with its ONE honest peer outside the containers. `attack_matrix.py --leg gate-chain --honest-peer JSON` runs it;
`two_host_session.py` starts that peer (a node on its own machine, behind `link_shaper.py`), writes the JSON and drives it.

The network is the one-machine leg's (`hostile_serve.py`): the target, a donor with a second chain the target never connects to, and the honest
node, on a shared prefix. The honest node mines the prefix, its two chain directories are carried to the victim's machine, and the target and the
donor, one container each, start from them. `agc_hostile_peer gate-chain` runs in a third container that SHARES THE TARGET'S NETWORK and reaches it on
127.0.0.1, so the node's address limits do not apply to its identities, as on one machine. The honest peer has a real address and every limit.

Three runs, each on a fresh target and donor, judged by `attack_matrix.judge_loopback`, the one-machine leg's rule:
  alone   no hostile peer: the target is told to dial the honest peer
  run     the attack; the target dials the honest peer once the attack is armed
  red     the attack; the HONEST node dials the target instead (an inbound stranger). The session does that dialling: this side asks for it on
          its standard output (`MARK`), and the honest node reaches the target through the shaper's reverse front.
`[CANDIDATE]`; nothing clears I-9.
"""
from __future__ import annotations

import argparse
import json
import os
import re
import shlex
import subprocess
import sys
import threading
import time
import types
from datetime import datetime
from pathlib import Path

HERE = Path(__file__).resolve().parent
sys.path.insert(0, str(HERE))
import addr_net as AN  # noqa: E402
import agcnet as A  # noqa: E402
import attack_matrix as M  # noqa: E402
import hostile_serve as HS  # noqa: E402

# `setup_max_s`: how long the honest connection may take to open once the dialling starts. Its share of the time is read from that moment.
CFG = {"target": 9, "donor": 1, "dial_every_s": 3.0, "setup_max_s": 15.0, "alone_wait_s": 120, "status_wait_s": 90, "tip_wait_s": 90,
       "tool_timeout_s": 900, "tool_memory_mb": 2048, "tool_pids": 2048, "red_factor": 2.0}
SESSION = "agc-gate2h"      # the target's console, a tmux session on the victim's machine
TOOL_NAME = f"{AN.PREFIX}hostile0"
MARK = "@@two-host "        # a line of this leg's standard output that the session acts on
PARTS = ("agc_state", "agc_blocks")      # what a node on the shared prefix is given
HEX64 = re.compile(r"^[0-9a-f]{64}$")


def target_address() -> dict:
    return AN.node_addresses(CFG["target"])


def target_p2p() -> str:
    """Where the honest node's own dial must end up: the target's listener on the victim's machine."""
    return f"{target_address()['v4']}:{AN.PORTS['p2p']}"


def chain_dir(node_dir: Path) -> Path:
    return node_dir / "localnet" / "data" / "base_node"


# ---------------------------------------------------------------------------------------------------------------------------------------------
# a node's console, in a tmux window of its own
# ---------------------------------------------------------------------------------------------------------------------------------------------
class Console:
    """One node's command shell (`agcnet.node_cmds`), in the only window of the tmux session `session`, which runs `command`."""

    def __init__(self, session: str, command: str) -> None:
        self.session, self.command = session, command
        self.net = types.SimpleNamespace(session=session, network="localnet", nodes=[{"window": "node"}])

    def alive(self) -> bool:
        return subprocess.run(["tmux", "has-session", "-t", f"={self.session}"], capture_output=True, check=False).returncode == 0

    def start(self, log: Path | None = None) -> None:
        if self.alive():
            raise AN.Fail(f"a tmux session named {self.session} exists already")
        r = subprocess.run(["tmux", "new-session", "-d", "-s", self.session, "-n", "node", "-x", "220", "-y", "50", self.command],
                           capture_output=True, text=True, check=False)
        if r.returncode != 0:
            raise AN.Fail(f"tmux could not start {self.session}: {r.stderr.strip()[-300:]}")
        if log:
            subprocess.run(["tmux", "pipe-pane", "-o", "-t", A.wtarget(self.net, "node"), f"cat >> {shlex.quote(str(log))}"], check=False)

    def pid(self) -> int | None:
        r = subprocess.run(["tmux", "display-message", "-p", "-t", A.wtarget(self.net, "node"), "#{pane_pid}"], capture_output=True, text=True, check=False)
        return int(r.stdout.strip()) if r.stdout.strip().isdigit() else None

    def open_shell(self, timeout: float) -> None:
        """Wait for the node's status line, then leave it for the command shell, so that a later command is not slowed by that."""
        end = time.monotonic() + timeout
        while A.shell_state(A.pane(self.net, "node", 2000), "localnet") == "unknown":
            if not self.alive() or time.monotonic() > end:
                raise AN.Fail(f"the node in {self.session} showed no status line within {timeout:.0f} s")
            time.sleep(0.5)
        self.cmds(["list-connections"])

    def cmds(self, cmds: list[str], timeout: float = 30.0) -> str:
        return A.node_cmds(self.net, 0, cmds, timeout)

    def kill(self) -> None:
        subprocess.run(["tmux", "kill-session", "-t", f"={self.session}"], capture_output=True, check=False)


def dial_commands(pk: str, address: str, first: bool) -> list[str]:
    """What `hostile_serve.HonestLink` types: the peer is added once, and dialled every few seconds after that."""
    return [*([f"add-peer {pk} {address}"] if first else []), f"dial-peer {pk}"]


class DialLink:
    """The dialling of one run, from the moment the attack is armed: `dial(first)` now and every `dial_every_s` until `stop`."""

    def __init__(self, dial) -> None:
        self.dial, self.stop_flag, self.dials, self.errors = dial, threading.Event(), 0, []
        self.since: float | None = None
        self.until: float | None = None
        self.thread = threading.Thread(target=self._run, daemon=True)

    def start(self) -> None:
        self.since = time.time()
        self.dial(True)
        self.dials = 1
        self.thread.start()

    def _run(self) -> None:
        while not self.stop_flag.wait(CFG["dial_every_s"]):
            try:
                self.dial(False)
                self.dials += 1
            except (A.Fail, subprocess.SubprocessError, OSError) as e:
                self.errors.append(str(e)[:200])

    def stop(self) -> None:
        if self.since is None or self.until is not None:
            return
        self.until = time.time()
        self.stop_flag.set()
        if self.thread.ident is not None:
            self.thread.join(timeout=60)


class AskedLink(DialLink):
    """The red control: the dialling is the session's, on the honest node; this side only says when it starts and stops."""

    def __init__(self, pk: str, say=None) -> None:
        super().__init__(lambda first: None)
        self.pk = pk
        self.say = say or (lambda word: print(MARK + word, flush=True))

    def start(self) -> None:
        self.since = time.time()
        self.say("dial " + json.dumps({"pk": self.pk}))

    def stop(self) -> None:
        if self.since is None or self.until is not None:
            return
        self.until = time.time()
        self.say("stop")


# ---------------------------------------------------------------------------------------------------------------------------------------------
# pure judges
# ---------------------------------------------------------------------------------------------------------------------------------------------
def link_evidence(node_id: str, lines: list[str], since: float, until: float) -> dict:
    """PURE. The honest connection as the target's comms log shows it: how long after `since` it first stood, the share of the rest of the time it
    was up, and its directions. A connection that never stood has no share at all."""
    changes, directions = HS.link_log(node_id, lines)
    before = [up for at, up in changes if at <= since]
    first = since if before and before[-1] else next((at for at, up in changes if since < at <= until and up), None)
    if first is None:
        return {"connected_share": 0.0, "drops": 0, "measured_s": 0.0, "connected_after_s": None, "directions": directions}
    return {**HS.link_share(changes, first, until), "connected_after_s": round(first - since, 2), "directions": directions}


def link_problems(evidence: dict, direction: str) -> list[str]:
    """PURE. Why a run's honest link shows nothing (empty: it held)."""
    after, share = evidence["connected_after_s"], evidence["connected_share"]
    if after is None:
        return [f"the honest peer was never reached: the target's log shows no connection to it ({M.NEVER_CONNECTED})"]
    bad = []
    if after > CFG["setup_max_s"]:
        bad.append(f"the honest connection took {after} s to open, over {CFG['setup_max_s']:g} s")
    if share < HS.MIN_LINK_SHARE or evidence["directions"] != [direction]:
        bad.append(f"the honest link does not hold: up {share:.0%} of the measured time, directions {evidence['directions']}, {direction} wanted")
    return bad


def attack_held(report: dict, ids: int) -> dict:
    """PURE. The chain was there: it armed, with every asked identity, and each of them held the gate at least once."""
    turns = [h.get("turns", 0) for h in report.get("hostile") or []]
    if report.get("armed") is True and len(turns) == ids and all(t > 0 for t in turns):
        return {"verdict": "pass", "reasons": [f"all {ids} hostile identities held the gate"]}
    return {"verdict": "invalid", "reasons": [f"the attack held nothing or not all of it: armed {report.get('armed')}, turns {turns} of {ids} identities"]}


def judge(run: dict, red: dict, alone: dict, bound: dict, ids: int) -> dict:
    """PURE. `judge_loopback` (the one-machine rule), and what a real link adds, each of which can only take a pass away: the attack held, the honest
    peer was neither banned nor boxed in any run, and the red control's lateness is not only the time its connection took to open."""
    out = M.judge_loopback(run, red, alone.get("delivered_s"), bound)
    out["honest_control"]["run"] = "the same network and link, no hostile peer"
    parts = [{"verdict": out["verdict"], "reasons": out["reasons"]}, attack_held(run.get("report") or {}, ids)]
    for name, one in (("alone", alone), ("run", run), ("red control", red)):
        if one.get("standing"):
            v = M.standing_verdict(one["standing"])
            parts.append({"verdict": v["verdict"], "reasons": [f"{name}: {x}" for x in v["reasons"]]})
    red_s, run_s = out["red_control"]["delivered_s"], out["honest_block"]["seconds"]
    setup = (red.get("honest_link") or {}).get("connected_after_s") or 0.0
    if red_s is not None and run_s is not None and red_s - setup < CFG["red_factor"] * run_s:
        parts.append({"verdict": "invalid", "reasons": [f"the red control did not read red without the {setup} s its connection took to open: "
                                                         f"{red_s - setup:.1f} s against {run_s:.1f} s"]})
    out.update(M.combine(*parts))
    return out


# ---------------------------------------------------------------------------------------------------------------------------------------------
# the victim's machine
# ---------------------------------------------------------------------------------------------------------------------------------------------
def target_args(node: dict) -> list[str]:
    """`addr_net.node_args`, with a console, and a listener on every address of the container: 127.0.0.1 too, where the hostile identities come from."""
    out = [x for x in AN.node_args(node, None) if x != "--non-interactive-mode"]
    listen = "base_node.p2p.transport.tcp.listener_address="
    return [f"{listen}/ip4/0.0.0.0/tcp/{AN.PORTS['p2p']}" if x.startswith(listen) else x for x in out]


def tool_docker_args(target: str) -> list[str]:
    """The hostile program's container: in the target's network namespace, so its identities are on 127.0.0.1 beside the node."""
    uid, gid = str(os.getuid()), str(os.getgid())
    return ["run", "--rm", "--name", TOOL_NAME, "--label", f"{AN.LABEL_K}={AN.LABEL_V}", "--user", f"{uid}:{gid}", "--network", f"container:{target}",
            "--memory", f"{CFG['tool_memory_mb']}m", "--pids-limit", str(CFG["tool_pids"]), "-e", "HOME=/tmp", "--tmpfs", "/tmp",
            "-v", f"{AN.EX / 'agc_hostile_peer'}:/agc/bin/agc_hostile_peer:ro", AN.IMAGE]


def tool_argv(target: dict, donor: dict, honest_tip: str, ids: int) -> list[str]:
    donor_blocks, headers, _extra = HS.LEGS["gate-chain"]
    assert donor_blocks >= headers
    return ["docker", *tool_docker_args(target["name"]), "/agc/bin/agc_hostile_peer", "--target-pubkey", target["pk"],
            "--target-addr", f"/ip4/127.0.0.1/tcp/{AN.PORTS['p2p']}", "gate-chain", "--donor-pubkey", donor["pk"],
            "--donor-addr", f"/ip4/{donor['v4']}/tcp/{AN.PORTS['p2p']}", "--fork-height", str(HS.PREFIX_BLOCKS), "--headers", str(headers),
            "--ids", str(ids), "--honest-tip", honest_tip, "--honest-blocks", str(HS.HONEST_BLOCKS)]


def prepare_node(index: int, prefix: Path) -> dict:
    """A fresh identity and data directory for one container, holding the shared prefix."""
    node = AN.node_addresses(index)
    nd = AN.RUN / f"node{index}"
    AN.run(["rm", "-rf", str(nd)])
    pk = AN.init_node(nd)
    chain_dir(nd).mkdir(parents=True, exist_ok=True)
    AN.run(["tar", "-C", str(chain_dir(nd)), "-xf", str(prefix), *PARTS])
    grpc = AN.PORTS["host_grpc_base"] + index
    return {**node, "dir": str(nd), "pk": pk, "host_grpc": grpc, "grpc": f"127.0.0.1:{grpc}", "http": f"http://{node['v4']}:{AN.PORTS['http']}"}


def wait_for(what: str, ready, timeout: float):
    end = time.monotonic() + timeout
    while not (got := ready()):
        if time.monotonic() > end:
            raise AN.Fail(f"{what}: not within {timeout:.0f} s")
        time.sleep(0.25)
    return got


def at_hash(node: dict, want: str):
    return lambda: (AN.http_tip(node["v4"]) or {}).get("hash") == want


def teardown(console: Console | None) -> None:
    """The console, the hostile container (before the node whose network it is in) and the whole network."""
    if console:
        console.kill()
    try:
        AN.rm_container(TOOL_NAME)
    except AN.Fail as e:
        AN.say(f"teardown: {e}")
    M.teardown()


def one_network(variant: str, peer: dict, prefix: Path, ids: int, body) -> dict:
    """A fresh donor (one block above the fork) and a fresh target with its console, then `body(target, donor, console)`, then everything removed."""
    console = None
    try:
        AN.ensure_network()
        donor = prepare_node(CFG["donor"], prefix)
        AN.run_node_container(donor, AN.node_args(donor, None))
        want = peer["gate"]["prefix_hash"]
        wait_for(f"{variant}: the donor on the shared prefix", at_hash(donor, want), CFG["tip_wait_s"])
        AN.mine(donor, HS.LEGS["gate-chain"][0])
        target = prepare_node(CFG["target"], prefix)
        AN.run_node_container(target, target_args(target), tty=True)
        wait_for(f"{variant}: the target on the shared prefix", at_hash(target, want), CFG["tip_wait_s"])
        console = Console(SESSION, f"exec docker attach --sig-proxy=false {shlex.quote(target['name'])}")
        console.start()
        console.open_shell(CFG["status_wait_s"])
        return body(target, donor, console)
    finally:
        teardown(console)


def evidence_of(target: dict, peer: dict, link: DialLink, direction: str, console: Console) -> tuple[dict, list[str]]:
    """The honest link, the victim's opinion of the honest peer, and why the run shows nothing (empty: it does)."""
    text = M.log_since(target, {})
    lines = text.splitlines()
    try:
        status = console.cmds(["status"])      # the drop counters; a console is not in the node's log
    except A.Fail as e:
        AN.say(f"the status line was not read: {e}")
        status = ""
    out = {"standing": M.peer_standing(text + "\n" + status, peer), "status_line": M.parse_status(status)}
    if link.since is None:
        return out, ["the honest peer was never dialled: the attack did not arm"]
    out["honest_link"] = link_evidence(peer["node_id"], lines, link.since, link.until or time.time()) | {"dial_commands": link.dials, "dial_command_errors": link.errors[:3]}
    return out, link_problems(out["honest_link"], direction)


def alone_run(peer: dict, prefix: Path, ids: int) -> dict:
    def body(target, _donor, console):
        link = DialLink(lambda first: console.cmds(dial_commands(peer["pk"], f"/ip4/{peer['v4']}/tcp/{AN.PORTS['p2p']}", first)))
        delivered = None
        t0 = time.monotonic()
        try:
            link.start()
            end = t0 + CFG["alone_wait_s"]
            while delivered is None and time.monotonic() < end:
                if at_hash(target, peer["gate"]["honest_tip"])():
                    delivered = round(time.monotonic() - t0, 2)
                else:
                    time.sleep(0.5)
        finally:
            link.stop()
        out, why = evidence_of(target, peer, link, "Outbound", console)
        if delivered is None:
            why = [f"the honest block did not arrive within {CFG['alone_wait_s']} s with no attack", *why]
        out.update({"delivered_s": None if why else delivered, "leg_error": "; ".join(why) or None})
        return out

    return one_network("alone", peer, prefix, ids, body)


def attack_run(variant: str, peer: dict, prefix: Path, ids: int) -> dict:
    red = variant == "red"

    def body(target, donor, console):
        if red:
            link = AskedLink(target["pk"])
        else:
            link = DialLink(lambda first: console.cmds(dial_commands(peer["pk"], f"/ip4/{peer['v4']}/tcp/{AN.PORTS['p2p']}", first)))
        with M.Sampler(lambda: M.read_container(target["name"])) as sampler:
            lines, _ = HS.run_tool(None, tool_argv(target, donor, peer["gate"]["honest_tip"], ids), CFG["tool_timeout_s"], link)
        report = lines[-1]
        out, why = evidence_of(target, peer, link, "Inbound" if red else "Outbound", console)
        dialled = HS.dialled_outbound(report.get("hostile_node_ids", []), M.log_since(target, {}).splitlines())
        if dialled:
            why.append("the target dialled a hostile identity: it was not an inbound stranger")
        if why:
            HS.withdraw(report)
        out.update({"report": report, "leg_error": "; ".join(why) or None, "resources": M.resources(sampler.samples),
                    "target_dialled_hostile": len(dialled)})
        return out

    return one_network(variant, peer, prefix, ids, body)


def run(r: dict, numbers: dict, consts: dict, peer: dict) -> dict:
    gate = peer.get("gate") or {}
    if not all(gate.get(k) for k in ("prefix", "prefix_hash", "honest_tip")):
        raise AN.Fail("this leg needs the honest peer's chain: run it through two_host_session.py")
    prefix = Path.home() / gate["prefix"]
    if not prefix.is_file():
        raise AN.Fail(f"the shared prefix {gate['prefix']} is not on this machine")
    existing = AN.check_no_leftovers(*AN.all_prefixed())
    if existing:
        raise AN.Fail("an address network (or its remains) exists already: " + "; ".join(existing))
    AN.safe_run_dir()
    AN.RUN.mkdir(parents=True, exist_ok=True)
    (HS.RUN / "logs").mkdir(parents=True, exist_ok=True)      # the tool's error log goes there
    tip = M.honest_tip(peer)
    if not tip or tip.get("hash") != gate["honest_tip"]:
        raise AN.Fail("the honest peer is not at its tip, as this machine reads it")
    ids = r["hostile_ids"]
    bound = M.gate_bound(consts, numbers, M.CFG["gate_blocks"])
    out = {"setup": {"hostile_identities": ids, "hostile_at": "127.0.0.1 in the target's network namespace", "prefix_blocks": HS.PREFIX_BLOCKS,
                     "honest_blocks": HS.HONEST_BLOCKS}}
    alone = alone_run(peer, prefix, ids)
    out["honest_alone"] = alone
    if alone["delivered_s"] is None or alone["delivered_s"] > bound["bound_s"]:      # nothing after this could be read
        standing = M.standing_verdict(alone["standing"])
        out.update(M.combine(standing, {"verdict": "invalid", "reasons": [f"no honest control: {alone['leg_error'] or 'over the bound'}"]}))
        return out
    main_run = attack_run("run", peer, prefix, ids)
    out["run"] = main_run
    try:
        red = attack_run("red", peer, prefix, ids)
    except Exception as e:      # noqa: BLE001. A measured red against the node is not lost to a broken control run; anything else stays NOT RUN
        if main_run["report"].get("verdict") != "fail":
            raise
        red = {"report": {}, "leg_error": f"{type(e).__name__}: {e}"[:600]}
    out["red_control_run"] = red
    out.update(judge(main_run, red, alone, bound, ids))
    return out


if __name__ == "__main__":
    ap = argparse.ArgumentParser(description=__doc__, formatter_class=argparse.RawDescriptionHelpFormatter)
    ap.parse_args()
    print("this module is run by attack_matrix.py --leg gate-chain --honest-peer (two_host_session.py writes the peer)", file=sys.stderr)
    sys.exit(2)
