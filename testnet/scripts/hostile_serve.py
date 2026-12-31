#!/usr/bin/env python3
"""Story 20.8 (D-834): the live legs of `agc_hostile_peer`'s serve mode. LocalNet, loopback, THREE agc_node processes and no monerod
(`agc_miner` uses its canned Monero template):

    node 0  the TARGET. It starts with no seeds.
    node 1  the HONEST peer. The target is told to dial it only once the tool has armed its attack.
    node 2  the DONOR: a real second chain. Nothing ever points the target at it.

The three chains share a prefix: the donor mines it, stops, and its `agc_state` and `agc_blocks` directories are copied into the two
others before they first start (so the target never had a connection to the donor). Then the donor mines its own blocks above the fork and
the honest node its own. The TOOL states the verdict (`pass`, `fail`, `invalid`); this script adds nothing to it and types none; it can only WITHDRAW one (to `invalid`) when the honest link did not hold.

    python3 testnet/scripts/hostile_serve.py --leg serve-honest|serve-thin|tip-flood|gate-chain|junk-pieces|header-replay
    options: --advertise-node  the hostile identities say they are NODES, so the target's own DHT may dial them back (E1, E2); without it
                              they say they are clients and stay inbound strangers, which is what the four scripts are about
             --node-bin PATH   the agc_node to run in all three places (a red control's build); default node/target/release/agc_node
             --out FILE        the result JSON (default testnet/results/story-20-8/<leg>.json)
             --ids N           Story 20.22a: that many hostile identities (the legs that take `--ids`); needs --out
             --leg honest-alone Story 20.22a: the honest control of the serving legs: the same network, NO hostile peer; the target dials the honest
                               node and the time to its tip is recorded; needs --out
             --honest-dials    Story 20.22a: the red control. The HONEST node dials the target, so it is an inbound stranger like the
                               attackers and no defence for a peer the target chose applies to it; needs --out

Story 19.19 (D-834, DW-1123, DW-1124): two more legs, written here and RUN after the no-test window (see `docs/operations/private-testnet.md`):

    python3 testnet/scripts/hostile_serve.py --leg h4-fresh-key       H4 (DR-8): headers on a fresh RandomX key each, a reorg of the target's own 3 blocks beside it
    python3 testnet/scripts/hostile_serve.py --leg h5-oversized-extra H5 (DR-14): one header whose coinbase extra field claims 32 MiB and holds 20 bytes
    python3 testnet/scripts/hostile_serve.py --plan --leg h4-fresh-key     starts NOTHING (no process, no port, no write): the processes, ports, memory,
                                                                          commands, pass conditions and the red-control commands, as JSON
    options: --bystanders N   idle nodes on the shared prefix that the target is also told to dial (default 7 for these two legs: ten processes in all,
                              the victim, the honest peer, the donor and seven bystanders; 0 for every other leg)
             --red PATCHED_NODE_BIN  the RED CONTROL: the same leg against an agc_node built from a scratch copy with the defence removed (the patch is
                              under testnet/patches/ and is never applied to this tree). The tool still states its own verdict; the leg only reads `fail`
                              as the red it was built to show (exit 0) and `pass` as a control that showed nothing (exit 1). Needs --out.

Exit status: 0 the tool said pass, 1 fail, 2 invalid or the leg itself broke. The network is stopped (down.sh) however the leg ends.
Loopback is one operator: nothing here shows propagation or independence. [CANDIDATE]; nothing clears I-9.
"""
from __future__ import annotations

import argparse
import datetime
import hashlib
import json
import os
import re
import shutil
import subprocess
import sys
import time
from pathlib import Path

sys.dont_write_bytecode = True      # `--plan` writes nothing, not even a __pycache__

REPO = Path(__file__).resolve().parents[2]
SCRIPTS = REPO / "testnet" / "scripts"
# Fixed, never inherited: a leg runs down.sh on this network and deletes RUN, so a shell set up for another testnet must not reach either.
RUN = (Path.home() / "scratch-tmp" / "agc-h208" / "run").resolve()
SESSION = "agc-h208"
os.environ["AGC_TESTNET_RUN"], os.environ["AGC_TESTNET_SESSION"] = str(RUN), SESSION      # before agcnet reads them, and for down.sh

sys.path.insert(0, str(SCRIPTS))
import agcnet as A  # noqa: E402
import hold_network as HN  # noqa: E402

TARGET, HONEST, DONOR = 0, 1, 2
BASE = 28400
BIN = REPO / "node" / "target" / "release"
TOOL = BIN / "examples" / "agc_hostile_peer"
PRESETS = ("a_common", "b_peer_seeds", "c_base_node_a", "c_base_node_b_mining_allow_methods", "c_base_node_c", "d_console_wallet",
           "f_merge_mining_proxy", "e_validator_node", "h_collectibles", "i_indexer", "j_dan_wallet_daemon")
MIN_FREE_GB = 5
MIN_LINK_SHARE = 0.8    # the honest link must be up at least this share of the measured time, or the run shows nothing
DEBUG_TARGET_LOG = False
SCOPE = "Loopback, three processes of one operator: it shows what one node does with these peers, not propagation and not independence."

# The shared prefix. 40 blocks: the target's ceiling for a claim one block above it is then sync_ceiling(41), far above the pace line of
# one header, which is the room junk pieces need (below 1,440 blocks the node declares the claimed HEIGHT as the sync's length).
PREFIX_BLOCKS = 40
HONEST_BLOCKS = 5       # above compact relay's 4, so the honest peer is synced through method 4
LEGS = {
    # leg: (donor blocks above the fork, headers claimed, extra tool arguments)
    "serve-honest": (3, 3, []),
    # Story 20.13: the same honest peer on a thin link: each header 7 s after the last, so its 3 headers take 21 s, over the target's 15 s zero-work limit
    "serve-thin": (3, 3, ["--header-gap-ms", "7000"]),
    "tip-flood": (1, 1, ["--ids", "10"]),
    "gate-chain": (1, 1, ["--ids", "2"]),
    "junk-pieces": (1, 1, []),
    "header-replay": (1, 1, ["--ids", "2"]),
}
# Story 19.19: the two proof-of-work legs. `tool` is the subcommand; `donor_extra` the blocks the donor mines above the fork (H4 serves one header on a
# fresh key for each, 80 of them: a node that built a cache for each pays about 28 s, which the leg's own `invalid` guard requires to be over twice the
# budget's); `target_extra` the target's OWN blocks above the fork (H4: the honest branch of 5 is then a reorg of 3, inside Story 19.4c's bound;
# H5: one, so that the target has built its 256 MiB RandomX cache before its memory is read, and the honest blocks do not add it to the growth).
# `target_env` is set for the target alone. H5: glibc reserves 64 MiB of address space for each new malloc arena, so four to six threads that allocate for the
# first time during the run moved VmPeak by 268 to 401 MiB, with the claim reserved or not. With one arena, what is left is the claim and the thread stacks.
POW_LEGS = {
    "h4-fresh-key": {"tool": "fresh-key", "donor_extra": 80, "headers": 80, "target_extra": 3, "extra": ["--reorg-depth", "3"], "bystanders": 7,
                     "result_dir": "story-19-19", "patch": "testnet/patches/story-19-19-h4-red.diff"},
    "h5-oversized-extra": {"tool": "oversized-extra", "donor_extra": 3, "headers": 1, "target_extra": 1, "extra": ["--claim", "reserve-32-mib", "--reorg-depth", "1"],
                           "target_env": {"MALLOC_ARENA_MAX": "1"},
                           "bystanders": 7, "result_dir": "story-19-19", "patch": "testnet/patches/story-19-19-h5-red.diff"},
}
BYSTANDER_FIRST = 3     # node numbers 3.. are the bystanders


def p2p(i: int) -> int:
    return BASE + 100 + 10 * i


def addr(i: int) -> str:
    return f"/ip4/127.0.0.1/tcp/{p2p(i)}"


def sha256(path: Path) -> str:
    return hashlib.sha256(path.read_bytes()).hexdigest()


def free_gb() -> float:
    for line in Path("/proc/meminfo").read_text().splitlines():
        if line.startswith("MemAvailable:"):
            return int(line.split()[1]) / (1024 * 1024)
    return 0.0


def node_dir(i: int) -> Path:
    return RUN / f"node{i}"


def config_path(i: int) -> Path:
    return node_dir(i) / "localnet" / "config" / "config.toml"


def pubkey(i: int) -> str:
    text = (node_dir(i) / "localnet" / "config" / "base_node_id.json").read_text()
    return json.loads("\n".join(l for l in text.splitlines() if not l.startswith("//")))["public_key"]


def init_nodes(node_bin: Path, bystanders: int = 0) -> None:
    for i in (TARGET, HONEST, DONOR, *range(BYSTANDER_FIRST, BYSTANDER_FIRST + bystanders)):
        cfg = config_path(i)
        cfg.parent.mkdir(parents=True, exist_ok=True)
        cfg.write_text("".join((REPO / "node" / "common" / "config" / "presets" / f"{p}.toml").read_text() + "\n" for p in PRESETS))
        subprocess.run([str(node_bin), "-b", str(node_dir(i)), "--network", "localnet", "--init", "--disable-splash-screen"],
                       stdin=subprocess.DEVNULL, stdout=subprocess.DEVNULL, stderr=subprocess.DEVNULL, timeout=60, check=False)
        props = {
            "base_node.p2p.transport.type": "tcp",
            "base_node.p2p.transport.tcp.listener_address": addr(i),
            "base_node.p2p.public_addresses": addr(i),
            "base_node.p2p.allow_test_addresses": "true",
            "base_node.use_libtor": "false",
            "base_node.http_wallet_query_service.port": str(p2p(i) + 2),
            "base_node.http_wallet_query_service.listen_ip": "127.0.0.1",
            "auto_update.check_interval": "0",
        }
        args = [str(node_bin), "-b", str(node_dir(i)), "--network", "localnet", "--disable-splash-screen", "--grpc-enabled",
                "--grpc-address", f"/ip4/127.0.0.1/tcp/{p2p(i) + 1}"]
        for k, v in props.items():
            args += ["-p", f"{k}={v}"]
        (node_dir(i) / "start.sh").write_text("#!/usr/bin/env bash\nexec " + " ".join(f"'{a}'" for a in args) + "\n")


class Net(A.Net):
    """The three nodes as agcnet's command-shell helpers know a network (no monerod, no miners list)."""

    def __init__(self, bystanders: int = 0) -> None:  # noqa: D107
        self.cfg = {"session": SESSION}
        self.session = SESSION
        self.nodes = [{"i": i, "pk": pubkey(i), "window": f"node{i}", "p2p": p2p(i), "grpc": p2p(i) + 1,
                       "http": f"http://127.0.0.1:{p2p(i) + 2}", "dir": str(node_dir(i))}
                      for i in (TARGET, HONEST, DONOR, *range(BYSTANDER_FIRST, BYSTANDER_FIRST + bystanders))]
        self.n = len(self.nodes)
        self.plan = None
        self.tunnels = {}
        self.tunnel_of_node = {}


def tip(i: int) -> dict | None:
    try:
        d = A.http_get(f"http://127.0.0.1:{p2p(i) + 2}/get_agc_tip", timeout=3)
    except (OSError, ValueError):
        return None
    return d if "health" in d else None


def wait_until(what: str, ready, timeout: float):
    end = time.monotonic() + timeout
    while time.monotonic() < end:
        got = ready()
        if got:
            return got
        time.sleep(0.5)
    raise A.Fail(f"{what}: not within {timeout:.0f} s")


def start_command(i: int, env: dict[str, str] | None = None) -> str:
    """The command of a node's tmux window. Every step execs the next, so that the pane's pid is the node's (`target_pid`)."""
    settings = "".join(f"{k}={v} " for k, v in (env or {}).items())
    return f"exec {'env ' + settings if settings else ''}bash {node_dir(i) / 'start.sh'}"


def start_node(i: int, env: dict[str, str] | None = None) -> None:
    has = subprocess.run(["tmux", "has-session", "-t", f"={SESSION}"], capture_output=True).returncode == 0
    cmd = start_command(i, env)
    if has:
        subprocess.run(["tmux", "new-window", "-d", "-t", f"={SESSION}:", "-n", f"node{i}", cmd], check=True)
    else:
        subprocess.run(["tmux", "new-session", "-d", "-s", SESSION, "-n", f"node{i}", "-x", "220", "-y", "50", cmd], check=True)
    (RUN / "logs").mkdir(exist_ok=True)
    subprocess.run(["tmux", "pipe-pane", "-o", "-t", f"={SESSION}:=node{i}", f"cat >> {RUN}/logs/node{i}.pane.log"], check=True)
    wait_until(f"node {i} did not open its HTTP port (see {RUN}/logs/node{i}.pane.log)", lambda: tip(i), 120)


def node_running(i: int) -> bool:
    r = subprocess.run(["tmux", "list-windows", "-t", f"={SESSION}", "-F", "#{window_name}"], capture_output=True, text=True)
    return f"node{i}" in r.stdout.split()


def stop_node(i: int) -> None:
    for _ in range(3):
        subprocess.run(["tmux", "send-keys", "-t", f"={SESSION}:=node{i}", "C-c"], capture_output=True)
        time.sleep(0.4)
    wait_until(f"node {i} did not stop", lambda: not node_running(i), 60)


def mine(i: int, blocks: int) -> None:
    """`agc_miner` with its canned Monero template, retried while the node's gRPC is not up yet."""
    mined = 0
    end = time.monotonic() + 90 + 20 * blocks
    while mined < blocks:
        r = subprocess.run([str(BIN / "agc_miner"), "--fail-fast", "--grpc", f"http://127.0.0.1:{p2p(i) + 1}", "--network", "localnet", "--miner-index", str(i),
                            "--blocks", str(blocks - mined), "--pause-ms", "50"], capture_output=True, text=True, timeout=60 + 20 * blocks)
        mined += sum(1 for line in r.stdout.splitlines() if line.startswith("{"))
        if mined < blocks:
            if time.monotonic() > end:
                raise A.Fail(f"agc_miner against node {i}: {mined} of {blocks} blocks; last error: {r.stderr[-400:]}")
            time.sleep(1)


def height_is(i: int, height: int):
    def ready():
        t = tip(i)
        return t if t and t.get("has_tip") and t.get("height") == height else None
    return ready


def build_network(node_bin: Path, donor_extra: int, target_extra: int = 0, bystanders: int = 0, target_env: dict[str, str] | None = None) -> dict:
    init_nodes(node_bin, bystanders)
    start_node(DONOR)
    mine(DONOR, PREFIX_BLOCKS)
    prefix = wait_until("the donor's prefix", height_is(DONOR, PREFIX_BLOCKS), 60)
    stop_node(DONOR)
    src = node_dir(DONOR) / "localnet" / "data" / "base_node"
    for i in (TARGET, HONEST, *range(BYSTANDER_FIRST, BYSTANDER_FIRST + bystanders)):
        dst = node_dir(i) / "localnet" / "data" / "base_node"
        dst.mkdir(parents=True, exist_ok=True)
        for part in ("agc_state", "agc_blocks"):
            shutil.rmtree(dst / part, ignore_errors=True)
            shutil.copytree(src / part, dst / part)
    if DEBUG_TARGET_LOG:
        # diagnosis only: the target's `agc::` log at debug (what the poll and the gate decided about each peer). Written on the first start.
        cfg = node_dir(TARGET) / "localnet" / "config" / "base_node" / "log4rs.yml"
        cfg.write_text(cfg.read_text().replace("  agc:\n    level: info", "  agc:\n    level: debug"))
    for i in (DONOR, HONEST, TARGET, *range(BYSTANDER_FIRST, BYSTANDER_FIRST + bystanders)):
        start_node(i, target_env if i == TARGET else None)
        wait_until(f"node {i} on the shared prefix", height_is(i, PREFIX_BLOCKS), 90)
        if tip(i)["hash"] != prefix["hash"]:
            raise A.Fail(f"node {i} is not on the shared prefix")
    mine(DONOR, donor_extra)
    mine(HONEST, HONEST_BLOCKS)
    # Story 19.19: the target's OWN blocks above the fork, so that the honest branch (heavier by the blocks it has over them) is a reorg of that depth
    if target_extra:
        assert target_extra < HONEST_BLOCKS, "the honest branch must be the heavier"
        mine(TARGET, target_extra)
    donor_tip = wait_until("the donor's chain", height_is(DONOR, PREFIX_BLOCKS + donor_extra), 60)
    honest_tip = wait_until("the honest chain", height_is(HONEST, PREFIX_BLOCKS + HONEST_BLOCKS), 60)
    target_tip = wait_until("the target's own blocks", height_is(TARGET, PREFIX_BLOCKS + target_extra), 60)
    if not target_extra and target_tip["hash"] != prefix["hash"]:
        raise A.Fail(f"the target left the shared prefix before the leg: {target_tip}")
    for i in range(BYSTANDER_FIRST, BYSTANDER_FIRST + bystanders):
        if tip(i)["hash"] != prefix["hash"]:
            raise A.Fail(f"bystander {i} left the shared prefix before the leg")
    return {"prefix": {"height": PREFIX_BLOCKS, "hash": prefix["hash"]}, "donor_tip": {"height": donor_tip["height"], "hash": donor_tip["hash"]},
            "honest_tip": {"height": honest_tip["height"], "hash": honest_tip["hash"]},
            "target_tip": {"height": target_tip["height"], "hash": target_tip["hash"]}, "target_own_blocks": target_extra}


class HonestLink:
    """Keeps the target dialling the honest node every few seconds from the moment the attack is armed, as an operator who names one good
    peer would. Why it is needed (measured 2026-11-28): in a three-node network the honest node's OWN DHT closes the target's inbound link
    about 5 s after it opens ("Discovering sync complete"), and nothing dials it again; a leg without this times a peer that is not there."""

    EVERY_S = 3.0

    def __init__(self, net: Net, bystanders: int = 0) -> None:
        import threading
        self.net, self.stop_flag, self.dials, self.errors = net, threading.Event(), 0, []
        self.bystanders = list(range(BYSTANDER_FIRST, BYSTANDER_FIRST + bystanders))
        self.thread = threading.Thread(target=self._run, daemon=True)
        self.since: float | None = None
        self.until: float | None = None

    def start(self) -> None:
        self.since = time.time()
        pk = self.net.nodes[HONEST]["pk"]
        A.node_cmds(self.net, TARGET, [f"add-peer {pk} {addr(HONEST)}", f"dial-peer {pk}"])
        self.dials = 1
        # Story 19.19: the other nodes of the ten, which the target is also told to dial (once): idle peers on the shared prefix
        for b in self.bystanders:
            bpk = self.net.nodes[b]["pk"]
            A.node_cmds(self.net, TARGET, [f"add-peer {bpk} {addr(b)}", f"dial-peer {bpk}"])
        self.thread.start()

    def _run(self) -> None:
        pk = self.net.nodes[HONEST]["pk"]
        while not self.stop_flag.wait(self.EVERY_S):
            try:
                A.node_cmds(self.net, TARGET, [f"dial-peer {pk}"], timeout=15)
                self.dials += 1
            except (A.Fail, subprocess.SubprocessError, OSError) as e:
                self.errors.append(str(e)[:200])

    def stop(self) -> None:
        if self.since is None or self.until is not None:
            return
        self.until = time.time()
        self.stop_flag.set()
        if self.thread.ident is not None:      # the first dial may have failed before the thread started
            self.thread.join(timeout=30)


def target_network_log() -> list[str]:
    """The target's comms log, the rolled files too (`network.<n>.log`, 10 MB each): a line that rolled out must not read as "never happened"."""
    logs = node_dir(TARGET) / "localnet" / "log" / "base_node"
    lines = (logs / "network.log").read_text(errors="replace").splitlines()
    for rolled in sorted(logs.glob("network.*.log")):
        lines += rolled.read_text(errors="replace").splitlines()
    return lines


def link_log(node_id: str, lines: list[str]) -> tuple[list[tuple[float, bool]], list[str]]:
    """From a node's comms log: (the times its connection to `node_id` changed, each with whether it was connected after it, in order; the
    directions of every connection to it)."""
    needle = f"Peer connection for node '{node_id}' transitioned from "
    changes = []
    for line in lines:
        if needle in line:
            stamp = datetime.datetime.strptime(line[:26], "%Y-%m-%d %H:%M:%S.%f").timestamp()
            changes.append((stamp, line.split(needle, 1)[1].split(" to ", 1)[1].startswith("Connected")))
    directions = sorted({line.split("Direction: ", 1)[1].split(",", 1)[0] for line in lines
                         if "PeerConnected(" in line and f"Node ID: {node_id[:16]}" in line and "Direction: " in line})
    return sorted(changes, key=lambda c: c[0]), directions


def honest_link_evidence(link: HonestLink) -> dict:
    """From the target's own comms log: the share of the measured time its connection to the honest node was up, and the DIRECTION of
    every such connection (every bound assumes the target dialled it: an inbound one would make the honest peer a stranger)."""
    node_id = json.loads("\n".join(l for l in (node_dir(HONEST) / "localnet" / "config" / "base_node_id.json").read_text().splitlines()
                                   if not l.startswith("//")))["node_id"]
    changes, directions = link_log(node_id, target_network_log())
    return link_share(changes, link.since, link.until) | {"directions": directions, "dial_commands": link.dials,
                                                          "dial_command_errors": link.errors[:3]}


def link_share(changes: list[tuple[float, bool]], since: float, until: float) -> dict:
    """`changes` = (time, connected after it), in order. The share of [since, until] spent connected, and the times it dropped in it."""
    connected, at, up, drops = False, since, 0.0, 0
    for stamp, now_connected in changes:
        if stamp > until:
            break
        if stamp > since:
            if connected:
                up += stamp - at
            if connected and not now_connected:
                drops += 1
            at = stamp
        connected = now_connected
    if connected:
        up += until - at
    span = max(until - since, 1e-9)
    return {"connected_share": round(up / span, 3), "drops": drops, "measured_s": round(span, 1)}


KEEPS_ON = {"push-squat", "tip-flood", "gate-chain", "junk-pieces", "header-replay"}      # what `--keep-attacking` does something for


def run_tool(net: Net, argv: list[str], timeout: float, link: HonestLink) -> tuple[list[dict], float | None]:
    """The tool's JSON lines. On its `armed` line the target is told to dial the honest node (and kept dialling it), nothing else. When another process holds the
    network (`hold_network.py`) the tool goes on attacking after its report: it is left running, and `hold_network` ends it before the teardown."""
    keep = HN.wanted() and KEEPS_ON & set(argv)
    if keep:
        argv = [argv[0], "--keep-attacking", *argv[1:]]
    errlog = open(RUN / "logs" / "tool.stderr.log", "w")
    proc = subprocess.Popen(argv, stdout=subprocess.PIPE, stderr=errlog, text=True)
    lines, dialled_in = [], None
    killer = None
    try:
        import threading
        killer = threading.Timer(timeout, proc.kill)
        killer.start()
        for raw in proc.stdout:
            if not raw.strip():
                continue
            js = json.loads(raw)
            lines.append(js)
            A.say(f"tool: {raw.strip()[:300]}")
            if js.get("phase") == "armed":
                t0 = time.monotonic()
                link.start()
                dialled_in = round(time.monotonic() - t0, 2)
            if keep and "verdict" in js:
                HN.KEPT.append(proc)
                return lines, dialled_in
        proc.wait(timeout=30)
    finally:
        link.stop()
        if killer:
            killer.cancel()
        if proc.poll() is None and proc not in HN.KEPT:
            proc.kill()
        errlog.close()
    if proc.returncode != 0:
        raise A.Fail(f"agc_hostile_peer exited {proc.returncode}: {(RUN / 'logs' / 'tool.stderr.log').read_text()[-1500:]}")
    return lines, dialled_in


def target_log_evidence() -> dict:
    """What the target itself said about the syncs (counts and a few lines): context beside the tool's verdict, never part of it."""
    path = RUN / "logs" / "node0.pane.log"
    text = path.read_text(errors="replace") if path.exists() else ""
    for f in sorted((node_dir(TARGET) / "localnet" / "log").rglob("*.log")):
        text += f.read_text(errors="replace")
    patterns = {"no_verified_progress": "no verified progress", "sync_ceiling": "reached its ceiling", "pre_empted": "took the sync gate before",
                "applied_blocks": ": applied ", "claim_not_met": "ClaimNotMet", "pace_floor": "under the pace floor"}
    out = {}
    for name, needle in patterns.items():
        hits = [l for l in text.splitlines() if needle in l]
        out[name] = {"lines": len(hits), "first": [h[:400] for h in hits[:2]]}
    return out


def hostiles_the_target_dialled(node_ids: list[str]) -> list[str]:
    """Which hostile identities the target's own comms log shows as an OUTBOUND connection (it dialled them: no longer strangers)."""
    return dialled_outbound(node_ids, target_network_log())


def dialled_outbound(node_ids: list[str], log_lines: list[str]) -> list[str]:
    """PURE. Which of these identities the log shows an outbound connection to."""
    outbound = []
    lines = [l for l in log_lines if "PeerConnected(" in l and "Direction: Outbound" in l]
    for n in sorted(set(node_ids)):
        if any(f"Node ID: {n[:16]}" in l for l in lines):
            outbound.append(n)
    return outbound


def leg_extra(leg: str, extra: list[str], ids: int | None) -> list[str]:
    """The leg's own tool arguments, with `--ids` replaced by `ids` where the leg has one (Story 20.22a). A leg without it refuses: its script has a fixed count."""
    if ids is None:
        return list(extra)
    if "--ids" not in extra:
        raise ValueError(f"the leg {leg} has no --ids: its identity count is fixed by the tool")
    out = list(extra)
    out[out.index("--ids") + 1] = str(ids)
    return out


def honest_alone(net: Net, chains: dict, link: HonestLink, timeout: float = 120.0) -> dict:
    """No hostile peer: the time from telling the target to dial the honest node until the target's tip is the honest tip."""
    want = chains["honest_tip"]["hash"]
    t0 = time.monotonic()
    try:
        link.start()
        wait_until("the honest block with no attack", lambda: (tip(TARGET) or {}).get("hash") == want, timeout)
    finally:
        link.stop()
    return {"script": "honest-alone", "verdict": "pass", "delivery": {"delivered_s": round(time.monotonic() - t0, 2)}}


# ---------------------------------------------------------------------------------------------------------------------------------------
# Story 19.19: the two proof-of-work legs' own helpers and their plan
# ---------------------------------------------------------------------------------------------------------------------------------------

LEG_NAMES = [*sorted(LEGS), *sorted(POW_LEGS), "honest-alone"]
RAM_GB_PER_NODE = 0.5       # docs/operations/private-testnet.md: about 5 GB for ten nodes
RAM_GB_TOOL = 1.0
NODE_BUILD = ("cd node && source ~/toolchains/autotools/env.sh && CARGO_BUILD_JOBS=4 TMPDIR=$HOME/scratch-tmp "
              "cargo build --release --no-default-features -p agc_node --bins --example agc_hostile_peer")

PASS_CONDITIONS = {
    "h4-fresh-key": [
        "Stated before the run, from the node's own numbers (`agc_hostile_peer fresh-key`, `hostile_peer/verdict.rs`):",
        "1. the hostile identity served the target one header on a fresh RandomX key for each of the 80 keys, each linked to the one before, valid at LocalNet's difficulty 1;",
        "2. the target's CPU (user + system, /proc/<pid>/stat) from before the hostile identity dialled to the end of the run stays under builds_allowed x 0.55 s + 4 s, with "
        "builds_allowed = (SEED_BUCKET_BURST + SEED_DIALLED_BURST) + 2 x (window / SEED_REFILL + 1), all read from pow_gate.rs; 0.55 s is Story 16.29's no-JIT figure of a build "
        "(19.4: 0.349 s with the JIT), both in testnet/results/story-19-4c/RESULTS.md;",
        "3. the run is INVALID, never a pass, if 80 keys at 0.349 s would not have cost a node with no budget at least twice that bound (the attack must be able to show a missing guard);",
        "4. the honest peer's 5 blocks (a reorg of the target's own 3, inside Story 19.4c's bound of 1,440) reach the target within one refill wait + TIP_TIMEOUT + sync_ceiling(5): "
        "19.4c's bound is at most one refill wait before the first build and none after;",
        "5. the cost D-905 accepted is MEASURED and printed: keys served, window, keys a minute, the target's CPU and its share of one core. The node exposes no cache-build counter "
        "and this story may not add one, so the builds themselves are not read.",
    ],
    "h5-oversized-extra": [
        "Stated before the run (`agc_hostile_peer oversized-extra`, `hostile_peer/verdict.rs`):",
        "1. the hostile identity served the target one header whose Monero coinbase extra field is `02 80 80 80 10` and 20 bytes (a length of 2^25 = 32 MiB, claimed in a field of 25 bytes), "
        "hand-built, with the coinbase merkle root recomputed over it; the target has one block of its own, so its RandomX cache (256 MiB) is built before the first reading, and it runs with one malloc arena (`MALLOC_ARENA_MAX=1`), so that the allocator does not reserve 64 MiB for each new thread;",
        "2. the target's VmHWM (peak resident) and VmPeak (peak virtual) grow by less than 16 MiB, half the claim, between before the hostile identity dialled and the end of the run "
        "(a reserved claim moves VmPeak by 32 MiB; a reservation that is never written does not move VmHWM, which is why both are read);",
        "3. the target's log, from the same moment, names the refusal (a line with `merge mining tag` or `extra field`);",
        "4. the honest peer's 5 blocks reach the target within TIP_TIMEOUT + sync_ceiling(5): the connection to the hostile identity does not slow it;",
        "5. INVALID, never a pass, if the process or the log cannot be read or no header was served.",
    ],
}


def scope_text(nodes: int) -> str:
    """SCOPE with the number of agc_node processes of THIS leg (three for the Story 20.8 legs, ten for the Story 19.19 ones)."""
    return SCOPE.replace("three processes", f"{nodes} agc_node processes")


def lib_ports() -> set[int]:
    """The ports lib.sh's private network (Story 4.1) uses at its default base: monerod B..B+2 and node i at B+100+10i..+2 for the ten nodes."""
    base = int(re.search(r"BASE_PORT_DEFAULT=(\d+)", (SCRIPTS / "lib.sh").read_text()).group(1))
    ports = {base, base + 1, base + 2}
    for i in range(10):
        ports |= {base + 100 + 10 * i + k for k in range(3)}
    return ports


def leg_config(leg: str) -> dict:
    if leg in POW_LEGS:
        c = POW_LEGS[leg]
        return {"tool": c["tool"], "donor_extra": c["donor_extra"], "headers": c["headers"], "target_extra": c["target_extra"], "extra": list(c["extra"]),
                "bystanders": c["bystanders"], "result_dir": c["result_dir"], "patch": c["patch"],
                "target_env": dict(c.get("target_env", {}))}
    donor_extra, headers, extra = LEGS.get(leg, (1, 1, []))
    return {"tool": "serve-honest" if leg == "serve-thin" else leg, "donor_extra": donor_extra, "headers": headers, "target_extra": 0, "extra": list(extra),
            "bystanders": 0, "result_dir": "story-20-13" if leg == "serve-thin" else "story-20-8", "patch": None, "target_env": {}}


def node_numbers(bystanders: int) -> list[int]:
    return [TARGET, HONEST, DONOR, *range(BYSTANDER_FIRST, BYSTANDER_FIRST + bystanders)]


def plan(leg: str, bystanders: int | None = None) -> dict:
    """What the leg would do, as data. PURE: it starts no process, binds no port, writes no file and reads only lib.sh."""
    cfg = leg_config(leg)
    count = cfg["bystanders"] if bystanders is None else bystanders
    roles = {TARGET: "the target (the victim)", HONEST: "the honest peer (the target is told to dial it when the attack arms)",
             DONOR: "the donor: a real second chain; nothing points the target at it"}
    processes = [{"node": i, "role": roles.get(i, "a bystander: idle on the shared prefix; the target is told to dial it once when the attack arms"),
                  "p2p_port": p2p(i), "grpc_port": p2p(i) + 1, "http_port": p2p(i) + 2, "start": f"bash {node_dir(i)}/start.sh (tmux window node{i} of session {SESSION})",
                  "ram_gb": RAM_GB_PER_NODE} for i in node_numbers(count)]
    ports = [port for proc in processes for port in (proc["p2p_port"], proc["grpc_port"], proc["http_port"])]
    clash_with_lib_sh = sorted(set(ports) & lib_ports())
    repeated = sorted({port for port in ports if ports.count(port) > 1})
    ram = round(RAM_GB_PER_NODE * len(processes) + RAM_GB_TOOL, 1)
    tool_argv = ["agc_hostile_peer", "--target-pubkey", "<node0 public key>", "--target-addr", addr(TARGET), cfg["tool"], "--donor-pubkey", "<node2 public key>",
                 "--donor-addr", addr(DONOR), "--fork-height", str(PREFIX_BLOCKS), "--headers", str(cfg["headers"]), *cfg["extra"],
                 "--honest-tip", "<node1 tip hash>", "--honest-blocks", str(HONEST_BLOCKS)]
    if leg in POW_LEGS:
        tool_argv += ["--target-pid", "<pid of node0's agc_node>", "--target-log", f"{RUN}/logs/node0.pane.log", "--target-log", f"{node_dir(TARGET)}/localnet/log/**/*.log"]
    out = f"testnet/results/{cfg['result_dir']}/{leg}.json"
    work = f"$HOME/scratch-tmp/h1919-red-{leg}"
    target_dir = f"$HOME/scratch-tmp/h1919-red-target-{leg}"
    red = None
    if cfg["patch"]:
        red = {
            "defence_removed": {"h4-fresh-key": "the new-seed budget: `self.seeds.admit(...)` in `verify_pow_once` no longer refuses (every key is built)",
                                "h5-oversized-extra": "the extra-field bound: `try_parse_extra_bounded`'s `grown` reserves the claim (`Vec::with_capacity(len)`) before reading"}[leg],
            "patch": cfg["patch"], "applied_to": "a scratch worktree only, never this tree",
            "commands": [
                f"git worktree add --detach {work} HEAD",
                f"git -C {work} apply {REPO}/{cfg['patch']}",
                f"cd {work}/node && source ~/toolchains/autotools/env.sh && CARGO_TARGET_DIR={target_dir} CARGO_BUILD_JOBS=4 TMPDIR=$HOME/scratch-tmp "
                "cargo build --release --no-default-features -p agc_node --bin agc_node",
                f"python3 testnet/scripts/hostile_serve.py --leg {leg} --red {target_dir}/release/agc_node --out testnet/results/{cfg['result_dir']}/{leg}-red.json",
                f"git worktree remove --force {work}",
            ],
            "expected": "the tool says `fail` (exit 0 of the red run); `pass` means the control showed nothing (exit 1), `invalid` means it did not run (exit 2)",
        }
    return {
        "leg": leg, "story": "19.19" if leg in POW_LEGS else "20.8", "plan_only": True, "starts": "nothing",
        "scope": scope_text(len(processes)), "processes": processes, "process_count": len(processes) + 1,
        "tool_process": {"role": "agc_hostile_peer: one process; its identities listen on free ports of 127.0.0.1 picked at run time (each checked loopback)", "ram_gb": RAM_GB_TOOL},
        "ports": sorted(ports), "port_clash_with_lib_sh_private_network": clash_with_lib_sh, "port_repeats": repeated,
        "ram_gb_needed": ram, "ram_gb_required_free": max(MIN_FREE_GB, ram + 1.0),
        "chains": {"shared_prefix_blocks": PREFIX_BLOCKS, "donor_blocks_above_the_fork": cfg["donor_extra"], "honest_blocks": HONEST_BLOCKS,
                   "target_own_blocks_above_the_fork": cfg["target_extra"], "headers_claimed": cfg["headers"]},
        "commands": {"build": NODE_BUILD, "run": f"down.sh first and last; python3 testnet/scripts/hostile_serve.py --leg {leg}", "tool": " ".join(tool_argv), "result": out},
        "pass_conditions": PASS_CONDITIONS.get(leg, ["as Story 20.8's verdict for this script"]),
        "red_control": red, "exit_status": "0 the tool said pass, 1 fail, 2 invalid or the leg broke",
    }


def target_pid() -> int:
    """The target's process id: the pane of its tmux window runs `exec bash start.sh`, which execs agc_node, so the pane's pid IS the node's."""
    r = subprocess.run(["tmux", "list-panes", "-t", f"={SESSION}:=node{TARGET}", "-F", "#{pane_pid}"], capture_output=True, text=True)
    pids = [int(x) for x in r.stdout.split()]
    if len(pids) != 1:
        raise A.Fail(f"the target's tmux window has {len(pids)} panes: {r.stdout!r} {r.stderr!r}")
    exe = Path(f"/proc/{pids[0]}/exe").resolve().name
    if exe != "agc_node":
        raise A.Fail(f"pid {pids[0]} is {exe!r}, not agc_node")
    return pids[0]


def target_log_files() -> list[str]:
    files = [RUN / "logs" / "node0.pane.log", *sorted((node_dir(TARGET) / "localnet" / "log").rglob("*.log"))]
    return [str(f) for f in files if f.exists()]


def withdraw(report: dict) -> None:
    """The leg never turns anything INTO a pass or a fail: it only withdraws one, and keeps what the tool had said."""
    if report.get("verdict") not in (None, "invalid"):
        report["verdict_withdrawn"], report["verdict"] = report["verdict"], "invalid"


def git(*args: str) -> str:
    return subprocess.run(["git", "-C", str(REPO), *args], capture_output=True, text=True).stdout.strip()


def main() -> int:
    ap = argparse.ArgumentParser(description=__doc__, formatter_class=argparse.RawDescriptionHelpFormatter)
    ap.add_argument("--leg", required=True, choices=LEG_NAMES)
    ap.add_argument("--node-bin", type=Path, default=BIN / "agc_node")
    ap.add_argument("--out", type=Path)
    ap.add_argument("--advertise-node", action="store_true")
    ap.add_argument("--debug-target-log", action="store_true", help="diagnosis: the target's agc:: log at debug")
    ap.add_argument("--ids", type=int)
    ap.add_argument("--honest-dials", action="store_true")
    ap.add_argument("--plan", action="store_true", help="print the leg's plan as JSON and start NOTHING")
    ap.add_argument("--bystanders", type=int, help="idle nodes the target also dials (default 7 for the Story 19.19 legs, 0 for the others)")
    ap.add_argument("--red", type=Path, metavar="PATCHED_NODE_BIN", help="the red control: run the leg against this agc_node, built with the defence removed")
    a = ap.parse_args()
    if a.plan:
        print(json.dumps(plan(a.leg, a.bystanders), indent=2))
        return 0
    if a.red:
        if a.leg not in POW_LEGS or not a.out:
            print("--red is for the Story 19.19 legs and needs --out: a red control must not overwrite the leg's own result", file=sys.stderr)
            return 2
        if a.node_bin != BIN / "agc_node":
            print("--red names the node build: do not give --node-bin too", file=sys.stderr)
            return 2
        a.node_bin = a.red
    global DEBUG_TARGET_LOG
    DEBUG_TARGET_LOG = a.debug_target_log
    if not a.out and (a.advertise_node or a.debug_target_log or a.ids is not None or a.honest_dials or a.node_bin != BIN / "agc_node"):
        print("a control or diagnostic run needs --out: it must not overwrite the leg's own result", file=sys.stderr)
        return 2      # never 1: a leg that did not run is not a red
    if a.leg == "honest-alone" and not a.out:
        print("honest-alone needs --out", file=sys.stderr)
        return 2
    cfg = leg_config(a.leg)
    out = a.out or REPO / "testnet" / "results" / cfg["result_dir"] / f"{a.leg}.json"
    tool_leg = cfg["tool"]      # serve-thin is serve-honest with a slow header stream
    bystanders = cfg["bystanders"] if a.bystanders is None else a.bystanders
    if bystanders and a.leg not in POW_LEGS:
        print("--bystanders is for the Story 19.19 legs", file=sys.stderr)
        return 2
    if not a.out and a.bystanders is not None and a.bystanders != cfg["bystanders"]:
        print("a leg with a different network than its own needs --out", file=sys.stderr)
        return 2
    for needed in (a.node_bin, TOOL, BIN / "agc_miner"):
        if not needed.exists():
            print(f"{needed} is missing: build it (cd node && cargo build --release --no-default-features -p agc_node --bins --example agc_hostile_peer)",
                  file=sys.stderr)
            return 2
    need = plan(a.leg, bystanders)["ram_gb_required_free"]
    if free_gb() < need:
        print(f"only {free_gb():.1f} GB of RAM available, this leg needs {need} GB", file=sys.stderr)
        return 2
    donor_extra, headers, extra = cfg["donor_extra"], cfg["headers"], cfg["extra"]
    try:
        extra = leg_extra(a.leg, extra, a.ids)
    except ValueError as e:
        print(e, file=sys.stderr)
        return 2
    result = {"leg": a.leg, "scope": scope_text(len(node_numbers(bystanders))), "started": time.strftime("%Y-%m-%d %H:%M:%S %z"), "repo_head": git("rev-parse", "HEAD"),
              "node_tree_uncommitted": git("status", "--porcelain", "--", "node").splitlines(), "agc_node": str(a.node_bin),
              "agc_node_sha256": sha256(a.node_bin), "tool_sha256": sha256(TOOL), "free_ram_gb_before": round(free_gb(), 1)}
    code = 2
    down = [str(SCRIPTS / "down.sh"), "--quiet"]
    try:
        subprocess.run(down, check=False)
        shutil.rmtree(RUN, ignore_errors=True)
        RUN.mkdir(parents=True)
        result["chains"] = chains = build_network(a.node_bin, donor_extra, cfg["target_extra"], bystanders, cfg["target_env"])
        result["target_env"] = cfg["target_env"]
        result["bystanders"] = bystanders
        net = Net(bystanders)
        if a.leg == "honest-alone":
            result["report"] = honest_alone(net, chains, HonestLink(net))
            code = 0
        else:
            argv = [str(TOOL), "--target-pubkey", net.nodes[TARGET]["pk"], "--target-addr", addr(TARGET),
                    *(["--advertise-node"] if a.advertise_node else []), tool_leg,
                    "--donor-pubkey", net.nodes[DONOR]["pk"], "--donor-addr", addr(DONOR),
                    "--fork-height", str(PREFIX_BLOCKS), "--headers", str(headers), *extra]
            if tool_leg != "serve-honest":
                argv += ["--honest-tip", chains["honest_tip"]["hash"], "--honest-blocks", str(HONEST_BLOCKS)]
            if tool_leg == "header-replay":
                argv += ["--target-config", str(config_path(TARGET))]
            if a.leg in POW_LEGS:
                # the tool reads the target's process and log itself; the leg only says which they are
                argv += ["--target-pid", str(target_pid()), *(x for f in target_log_files() for x in ("--target-log", f))]
            result["tool_arguments"] = argv[1:]
            if a.honest_dials:
                from push_squat import DirectionalHonestLink      # imported here: push_squat imports this module
                link = DirectionalHonestLink(net, reverse=True)
            else:
                link = HonestLink(net, bystanders)
            result["honest_dials"] = a.honest_dials
            lines, result["dial_command_took_s"] = run_tool(net, argv, timeout=900, link=link)
            result["report"] = lines[-1]
            result["target_tip_after"] = tip(TARGET)
            result["target_log"] = target_log_evidence()
            ids = lines[-1].get("hostile_node_ids", [])
            result["hostile_ids_the_target_dialled"] = {"of": len(set(ids)), "dialled": len(hostiles_the_target_dialled(ids))}
            word = lines[-1].get("verdict")
            why = []
            if not a.advertise_node and result["hostile_ids_the_target_dialled"]["dialled"]:
                why.append("the target dialled a hostile identity: it was not an inbound stranger")
            if link.since is not None:
                result["honest_link"] = honest_link_evidence(link)
                share, directions = result["honest_link"]["connected_share"], result["honest_link"]["directions"]
                wanted = ["Inbound"] if a.honest_dials else ["Outbound"]
                if share < MIN_LINK_SHARE or directions != wanted:
                    why.append(f"the honest link does not hold: up {share:.0%} of the measured time, directions {directions}")
            if why:
                # whatever the tool said, this run shows nothing.
                withdraw(lines[-1])
                result["leg_error"] = "; ".join(why)
            else:
                # only now, with the evidence read, does the tool's word become the exit status
                code = {"pass": 0, "fail": 1}.get(word, 2)
                if a.red:
                    # the red control: the defence is out of this build, so `fail` is the result it was built to show
                    result["red_control"] = {"expected": "fail", "tool_said": word, "red_shown": word == "fail", "node_build": str(a.red)}
                    code = {"fail": 0, "pass": 1}.get(word, 2)
            A.say(f"{a.leg}: the tool says {word}: {lines[-1].get('reasons')}")
    except Exception as e:      # noqa: BLE001. Every breakage: an uncaught one would exit 1, which reads as a red
        result["leg_error"] = f"{type(e).__name__}: {e}"
        if "report" in result:
            withdraw(result["report"])      # the evidence could not be checked
        A.say(f"{a.leg}: the leg broke: {result['leg_error']}")
    finally:
        HN.hold_network()
        subprocess.run(down, check=False)
    out.parent.mkdir(parents=True, exist_ok=True)
    out.write_text(json.dumps(result, indent=2) + "\n")
    A.say(f"wrote {out}")
    return code


if __name__ == "__main__":
    sys.exit(main())
