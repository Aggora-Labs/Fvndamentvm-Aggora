#!/usr/bin/env python3
"""Story 18.18 (D-828, D-829 A6; EA-11): A LIST ACTIVATED AT A HEIGHT RUNS ON TEN NODES. The ten-node drill of the hook Story 17.20 built, with the test-only
seventh list Story 17.21 added, before anyone depends on the hook. Nothing in this file has run (the no-test window): it is WRITTEN, plan-checked and OWED.

  python3 testnet/scripts/list_activation_e2e.py --plan           starts NOTHING (no process, no port, no write): prints the processes, ports, memory, H and its
                                                                  arithmetic, the checked heights, the pass conditions and the one command that runs it
  python3 testnet/scripts/list_activation_e2e.py --plan --json    the same as one JSON document
  python3 testnet/scripts/list_activation_e2e.py                  THE RUN, once, after the window: down.sh, up.sh --build (armed), `agc_live.py list-activation`,
                                                                  down.sh; the result goes to testnet/results/story-18-18/list_activation.json

WHY THIS FORM. The ten-node precedents are `agc_live.py` legs (`term-boundary`, Story 10.7; `partition-heal`; `restart`), and Story 16.31 makes every such leg END ON
THE SIX LIVENESS CHECKS (`@ends_on_liveness`; `test_liveness.py` fails a leg that does not). So the leg itself is `cmd_list_activation` in `agc_live.py` (a thin wrapper)
over `run()` below, and this file is also its driver (the `--plan` form of 20.23's `restart_poison_legs.py`, which this extends in style). The pure judges are here,
so `test_list_activation_e2e.py` (cases `story_18_18_`) shows each one red on the bad reading and green on the good one.

THE LEG (stated BEFORE any run; the verdict is the tool's, from the nodes' own bytes, never this prose):
 (1) Ten nodes on LocalNet, built with `--features test-list7`, started with AGC_LOCALNET_LIST7_HEIGHT=H (up.sh carries it into every node's start.sh, so a node
     the leg restarts is still armed). H = 40.
     ARITHMETIC. LocalNet's difficulty is 1 and `agc_miner` does no hashing, so a block costs what the node costs to verify and relay: Story 10.7 mined past 3,000
     blocks in about twenty minutes on ten nodes, so at most 0.4 s a block [MEASURED upper bound from that record; this leg's own figure is recorded]. The leg
     mines 40 + 8 = 48 blocks on the winning chain and 5 on the losing side: 53 blocks, at most about 21 s of mining; the rest of the run is the waits (a heal
     waits for one tip, a restarted node for its sync), so about 10 minutes with the build excluded [ESTIMATE]. H is not small enough to be below the block that
     the first blocks need (height 1+), and large enough that there is a stretch of version-0 blocks (H-10 .. H-1) to kill, partition and reorg across.
 (2) CHECKED HEIGHTS H-2 .. H+2 (38..42). At each of them EVERY node reports the same block hash (its own HTTP `/get_agc_hash_at`) and the same header version and
     `body_root` (read from that node's OWN stored block, its header bytes: version u16 at 0, body_root at 82; a record kept pruned has the same bytes after its
     8-byte magic), and each block read is LINKED to the node's own hash at the height below (its `prev_hash` must equal that hash: a stale file of an orphaned block
     cannot pass). The header version is the VERSION OF THE LIST SET (`lists::list_set`): version 0 below H (six lists, six roots folded into `body_root`), version
     1 from H (seven lists: the seventh root, the empty-list value when the block carries no item, is folded). So "the seventh root is absent before H and present from
     H" is read as: version 0 at H-2, H-1 and version 1 at H, H+1, H+2, on every node, with one `body_root` per height on every node. The seventh root is not served
     on its own by any route (the evidence route serves a payment's, and the seventh list has no gRPC route, Story 17.21).
 (3) THE SAME ACROSS (a) a SIGKILL restart of TWO nodes straddling H: node E (a non-miner of the first half) is killed at tip H-10 and restarted when the network tip
     is H+1 (it syncs ACROSS H); node L (a non-miner of the second half) is killed when its half's tip is H-1 and restarted when the network tip is H+1 (it must
     LEAVE its own branch and cross H); and (b) a PARTITION into five and five (every cross-half peer banned, as `partition-heal` does) at tip H-6, which HEALS after
     H: the first half (A) mines 7 blocks to H+1, the second (B) mines 5 to H-1; A is heavier, so B REORGS across to A's chain and then through H. During the partition
     each half agrees WITHIN itself at the heights it holds (checked, and the two halves must DIFFER above the fork: the partition is real), A's blocks at H and H+1 are
     version 1, B's at H-1 version 0. After the heal and the restarts: one tip, and (2) holds on all ten.
 (4) The leg ENDS on 16.31's liveness checks (`@ends_on_liveness("list-activation")`: L1 single tip equal to the last mined block, L4 no honest peer boxed or banned,
     L5 counters agree, L6 drop counters; L2 and L3 skipped by name) and FAILS if they fail.
 (5) The result records the commit, the machine, the nodes' hashes, versions and roots at every checked height, the times, and the verdict stated only by the tool.

Loopback, one operator, LocalNet only: agreement, never propagation. `[CANDIDATE]`; nothing here clears I-9. EA-11 is ADDRESSED by this file and CLOSED only by a run.
"""
from __future__ import annotations

import sys

sys.dont_write_bytecode = True      # --plan writes nothing, not even a __pycache__

import argparse
import json
import platform
import subprocess
import time
from pathlib import Path

HERE = Path(__file__).resolve().parent
REPO = HERE.parents[1]
sys.path.insert(0, str(HERE))

RESULTS = REPO / "testnet" / "results" / "story-18-18"
RESULT_FILE = "list_activation.json"
LEG = "list-activation"
# This driver's own numbers (a dict, as in the other tools: a module-level integer would read as a node constant to test_liveness.Guard).
CFG = {
    "H": 40,                  # the activation height armed in every node
    "early_kill_below_H": 10, # node E is killed when the tip is H - this
    "partition_below_H": 6,   # the partition starts when the tip is H - this
    "a_mines": 7,             # the first half mines this many blocks while cut: H-6 + 7 = H+1
    "b_mines": 5,             # the second half mines this many: H-6 + 5 = H-1 (still below H)
    "after_restart_blocks": 7,  # blocks mined after the restarts, so the checked heights are well below the tip
    "check_below": 2, "check_above": 2,
    "ban_s": 3600, "settle_s": 120, "heal_timeout_s": 300, "dial_after_s": 100, "restart_sync_s": 240,
    "min_free_mb": 6000, "nodes": 10, "up_wait_s": 900,
}
# Ports and memory, from lib.sh's plan (base B = 28100: monerod p2p B, rpc B+1, zmq B+2; node i: p2p B+100+10i, gRPC +1, HTTP +2). The same plan as the `eclipse` family of
# restart_poison_legs.py (so never beside it); disjoint from its loopback (28500..) and addr (29600..) families.
BASE_PORT = 28100
PORTS = [BASE_PORT, BASE_PORT + 1, BASE_PORT + 2] + [p for i in range(CFG["nodes"]) for p in (BASE_PORT + 100 + 10 * i, BASE_PORT + 101 + 10 * i, BASE_PORT + 102 + 10 * i)]
MEMORY_MB = 5200     # ten agc_node (about 420 MB each) and a regtest monerod (about 700 MB): up.sh's own figure
PROCESSES = "monerod regtest and 10 agc_node processes built with --features test-list7 (tmux session agc-testnet, testnet/run/)"
COMMAND = "python3 testnet/scripts/list_activation_e2e.py"
UP_ENV = {"AGC_LOCALNET_LIST7_HEIGHT": str(CFG["H"]), "AGC_CARGO_FLAGS": "--features test-list7"}
FOREIGN_NOTE = ("ports 28100..28292 are the plan of `testnet/scripts/lib.sh` and of every ten-node leg and of 20.23's `eclipse` family: never run beside any of them "
                "(`free -m` must show at least min_free_mb available; two loops use the machine in the same hours)")

# header offsets (borsh): version u16, height u64, prev_hash 32, timestamp u64, note_root 32, body_root 32, pow_algo u8 ...
OFF_VERSION, OFF_HEIGHT, OFF_PREV, OFF_NOTE, OFF_BODY = 0, 2, 10, 50, 82
HEADER_MIN = OFF_BODY + 32
PRUNED_MAGIC_BYTES = 8       # a pruned record: 8-byte magic, then the same header fields (pruned.rs)


# ---------------------------------------------------------------------------------------------------------------------------------------------
# pure: the plan
# ---------------------------------------------------------------------------------------------------------------------------------------------
def schedule(h: int | None = None) -> dict:
    """PURE. Every height the leg acts at, derived from H."""
    H = CFG["H"] if h is None else h
    part = H - CFG["partition_below_H"]
    return {"H": H, "early_kill_at": H - CFG["early_kill_below_H"], "partition_at": part, "a_tip": part + CFG["a_mines"], "b_tip": part + CFG["b_mines"],
            "late_kill_at": part + CFG["b_mines"], "restart_when_tip_at_least": H + 1, "final_tip": part + CFG["a_mines"] + CFG["after_restart_blocks"],
            "checked": list(range(H - CFG["check_below"], H + CFG["check_above"] + 1)),
            "mined_on_winning_chain": part + CFG["a_mines"] + CFG["after_restart_blocks"], "mined_on_losing_side": CFG["b_mines"]}


def expected_version(height: int, h: int) -> int:
    """PURE. The header version the schedule gives a block: 0 below H (six lists), 1 from H (the six plus the test-only seventh)."""
    return 0 if height < h else 1


def pick_victims(n: int, miners: list[int]) -> tuple[int, int]:
    """PURE. (E, L): the last NON-miner of the first half (E, killed before H) and of the second half (L, killed at H-1): a killed miner would stop the half it must
    mine on. Fails by name when a half has none."""
    half = n // 2
    first = [i for i in range(half) if i not in miners]
    second = [i for i in range(half, n) if i not in miners]
    if not first or not second:
        raise ValueError(f"every node of a half is a miner (miners {miners}): no node to kill; start with fewer --miners")
    return first[-1], second[-1]


def plan() -> dict:
    s = schedule()
    return {"leg": LEG, "story": "18.18", "H": s["H"], "schedule": s, "processes": PROCESSES, "ports": PORTS, "memory_mb": MEMORY_MB, "command": COMMAND,
            "up_environment": UP_ENV, "results_dir": "testnet/results/story-18-18/", "result": RESULT_FILE,
            "steps": [f"down.sh; up.sh --nodes {CFG['nodes']} --monero regtest --build with {UP_ENV}",
                      f"mine to {s['early_kill_at']} on node 0's half; all ten agree",
                      f"SIGKILL node E (a non-miner of the first half) at tip {s['early_kill_at']}",
                      f"mine to {s['partition_at']} (nine nodes); one tip",
                      f"partition 5|5 by banning every cross-half peer; the first half mines {CFG['a_mines']} to {s['a_tip']}, the second {CFG['b_mines']} to {s['b_tip']}",
                      f"SIGKILL node L (a non-miner of the second half) at its half's tip {s['late_kill_at']} (= H-1)",
                      "read each half's own blocks at the checked heights it holds; heal (lift the bans on the live nodes)",
                      f"restart E and L when the network tip is at least {s['restart_when_tip_at_least']} (= H+1); lift their restored bans; wait for one tip",
                      f"mine {CFG['after_restart_blocks']} more to {s['final_tip']}",
                      f"read every node's hash, header version and body_root at heights {s['checked']}",
                      "end on the six liveness checks (L2, L3 skipped by name); down.sh"],
            "pass_condition": (f"at heights {s['checked']} every node reports the SAME hash, version and body_root, version 0 below H={s['H']} and 1 from it, each block linked to the "
                               "node's own hash below; during the partition each half agrees within itself and the halves differ above the fork; after heal and restarts one tip; "
                               "the liveness checks pass"),
            "scope": "Loopback, one operator, LocalNet only: agreement, never propagation. [CANDIDATE]; nothing clears I-9."}


def plan_problems(p: dict) -> list[str]:
    """PURE. What is wrong with the plan: H must leave room below it for the early kill and the partition, the heights must be ordered, the halves' tips must put A across
    H and B below it (A heavier), the checked heights must straddle H, and every field a reader needs must be stated."""
    bad = []
    s = p["schedule"]
    H = s["H"]
    if H < CFG["early_kill_below_H"] + 3:
        bad.append(f"H={H} leaves no stretch of version-0 blocks to kill and partition in")
    if not s["early_kill_at"] < s["partition_at"] < H:
        bad.append("the early kill and the partition are not both below H, in that order")
    if not (s["a_tip"] > H - 1 and s["b_tip"] < H):
        bad.append(f"the first half's tip {s['a_tip']} must be at or above H and the second's {s['b_tip']} below it")
    if not s["a_tip"] > s["b_tip"]:
        bad.append("the first half must be the heavier side (the second half reorgs ACROSS H)")
    if s["late_kill_at"] != H - 1:
        bad.append("node L is killed at H-1")
    if s["restart_when_tip_at_least"] != H + 1:
        bad.append("the restarts are at H+1")
    if not (min(s["checked"]) < H <= max(s["checked"]) and s["checked"] == sorted(s["checked"])):
        bad.append("the checked heights do not straddle H")
    if max(s["checked"]) >= s["final_tip"]:
        bad.append("the checked heights must lie below the final tip (each is linked to the block above or below it)")
    if len(PORTS) != len(set(PORTS)):
        bad.append("a port is used twice")
    if CFG["nodes"] != 10:
        bad.append("the leg is a TEN-node drill")
    if CFG["nodes"] // 2 * 2 != CFG["nodes"]:
        bad.append("an odd node count cannot be split five and five")
    for k in ("processes", "ports", "memory_mb", "command", "steps", "pass_condition", "result", "up_environment"):
        if not p.get(k):
            bad.append(f"no {k}")
    if p["up_environment"].get("AGC_LOCALNET_LIST7_HEIGHT") != str(H):
        bad.append("the armed height is not H")
    if "test-list7" not in p["up_environment"].get("AGC_CARGO_FLAGS", ""):
        bad.append("the build does not carry the test-list7 feature")
    if p["memory_mb"] > 8000:
        bad.append(f"{p['memory_mb']} MB is more than the machine can give while the other loop runs")
    return bad


def print_plan(p: dict, as_json: bool) -> None:
    if as_json:
        print(json.dumps({"plan": p, "cfg": CFG, "note": FOREIGN_NOTE}, indent=1))
        return
    s = p["schedule"]
    print(f"{p['leg']}: {p['processes']}\n  ports {p['ports'][0]}..{p['ports'][-1]} ({len(p['ports'])})  memory ~{p['memory_mb']} MB\n  H = {s['H']} (armed through {p['up_environment']})")
    print(f"  heights: kill E at {s['early_kill_at']}, partition at {s['partition_at']}, first half to {s['a_tip']}, second half to {s['b_tip']}, kill L at {s['late_kill_at']}, "
          f"restart both at tip >= {s['restart_when_tip_at_least']}, final tip {s['final_tip']}; checked heights {s['checked']}")
    print(f"  blocks mined: {s['mined_on_winning_chain']} on the winning chain + {s['mined_on_losing_side']} on the losing side")
    for k, st in enumerate(p["steps"], 1):
        print(f"  step {k}: {st}")
    print(f"  command: {p['command']}\n  pass: {p['pass_condition']}\n  result: {p['results_dir']}{p['result']}\n  {FOREIGN_NOTE}\n  {p['scope']}")


# ---------------------------------------------------------------------------------------------------------------------------------------------
# pure: the judges (each reads what the nodes themselves hold)
# ---------------------------------------------------------------------------------------------------------------------------------------------
def parse_header(data: bytes, pruned: bool = False) -> dict:
    """PURE. The fields of a stored block's header that this leg judges. `pruned`: a record kept pruned has an 8-byte magic first."""
    o = PRUNED_MAGIC_BYTES if pruned else 0
    if len(data) < o + HEADER_MIN:
        raise ValueError(f"a stored block of {len(data)} B is too short for a header")
    return {"version": int.from_bytes(data[o + OFF_VERSION:o + OFF_VERSION + 2], "little"),
            "height": int.from_bytes(data[o + OFF_HEIGHT:o + OFF_HEIGHT + 8], "little"),
            "prev_hash": data[o + OFF_PREV:o + OFF_PREV + 32].hex(),
            "note_root": data[o + OFF_NOTE:o + OFF_NOTE + 32].hex(),
            "body_root": data[o + OFF_BODY:o + OFF_BODY + 32].hex()}


def linked(reading: dict, hash_below: str | None) -> bool:
    """PURE. A stored block counts only when its `prev_hash` is the node's OWN hash at the height below: a leftover file of an orphaned block is not linked."""
    return hash_below is not None and reading.get("prev_hash") == hash_below


def judge_heights(readings: dict, h: int, heights: list[int], nodes: list[int]) -> tuple[str, list[str]]:
    """PURE. `readings[node][height] = {"hash", "version", "body_root", "height", "linked"}`. PASS: every node has a linked reading at every height; one hash, one version
    and one body_root per height across the nodes; the version is the schedule's (0 below h, 1 from it); and `body_root` is 32 non-zero bytes."""
    why = []
    for height in heights:
        got = {n: readings.get(n, {}).get(height) for n in nodes}
        for n, r in got.items():
            if r is None:
                why.append(f"node {n} has no reading at height {height}")
            elif not r.get("linked"):
                why.append(f"node {n} at height {height}: the stored block is not linked to the node's own hash below it")
            elif r.get("height") != height:
                why.append(f"node {n}: the stored block at {height} says height {r.get('height')}")
        have = {n: r for n, r in got.items() if r is not None and r.get("linked") and r.get("height") == height}
        for field in ("hash", "version", "body_root"):
            vals = {r[field] for r in have.values()}
            if len(vals) > 1:
                why.append(f"height {height}: the nodes disagree on {field}: " + ", ".join(f"n{n}={str(r[field])[:12]}" for n, r in sorted(have.items())))
        want = expected_version(height, h)
        bad = sorted(n for n, r in have.items() if r["version"] != want)
        if bad:
            why.append(f"height {height}: nodes {bad} carry header version {sorted({have[n]['version'] for n in bad})}, the schedule gives {want}")
        zero = sorted(n for n, r in have.items() if not r["body_root"] or set(r["body_root"]) <= {"0"})
        if zero:
            why.append(f"height {height}: nodes {zero} report an empty body_root")
    return ("pass" if not why else "fail"), why


def judge_partition(a_readings: dict, b_readings: dict, h: int, fork: int, a_nodes: list[int], b_nodes: list[int], a_heights: list[int], b_heights: list[int]) -> tuple[str, list[str]]:
    """PURE. While the network is cut: each half agrees within itself on the heights it holds (`judge_heights` on each), and the halves DIFFER at the first height above
    the fork (the partition is real: a leg whose halves did not diverge proved nothing about a reorg)."""
    why = []
    va, wa = judge_heights(a_readings, h, a_heights, a_nodes)
    vb, wb = judge_heights(b_readings, h, b_heights, b_nodes)
    why += [f"first half: {w}" for w in wa] + [f"second half: {w}" for w in wb]
    first = fork + 1
    ha = {a_readings.get(n, {}).get(first, {}).get("hash") for n in a_nodes}
    hb = {b_readings.get(n, {}).get(first, {}).get("hash") for n in b_nodes}
    if None in ha or None in hb or ha & hb:
        why.append(f"the halves did not diverge at height {first} (the first above the fork {fork}): {sorted(str(x)[:10] for x in ha)} vs {sorted(str(x)[:10] for x in hb)}")
    return ("pass" if not why else "fail"), why


def verdict(parts: dict[str, tuple[str, list[str]]]) -> tuple[str, list[str]]:
    """PURE. The leg's own verdict from its judged parts: pass only when every part is a pass AND at least the three parts of the schedule were judged."""
    need = {"partition", "after_heal", "restarts"}
    why = [f"part {k} was not judged" for k in sorted(need - set(parts))]
    for k, (v, w) in parts.items():
        if v != "pass":
            why += [f"{k}: {x}" for x in w] or [f"{k}: {v}"]
    return ("pass" if not why else "fail"), why


# ---------------------------------------------------------------------------------------------------------------------------------------------
# the leg (OWED: nothing below has run). `L` is the agc_live module, passed in by cmd_list_activation so this file imports none of it.
# ---------------------------------------------------------------------------------------------------------------------------------------------
def kept_dir(net, i: int) -> Path:
    return Path(net.nodes[i]["dir"]) / "localnet" / "data" / "base_node" / "agc_blocks"


def read_block_header(net, i: int, height: int) -> dict | None:
    """Node i's OWN stored block at `height` (whole, or kept pruned), its header fields; None when it holds none."""
    d = kept_dir(net, i)
    for suffix, pruned in ((".agcblock", False), (".agcpruned", True)):
        p = d / f"{height:020}{suffix}"
        try:
            data = p.read_bytes()
        except OSError:                                  # absent, or replaced while we read: try the other suffix
            continue
        return parse_header(data[: PRUNED_MAGIC_BYTES + HEADER_MIN + 8] if pruned else data[: HEADER_MIN + 8], pruned)
    return None


def read_at(L, net, i: int, height: int) -> dict | None:
    """One node's reading at one height: its own HTTP hash, and its own stored block linked to its own hash at height-1."""
    try:
        hsh = L.hash_at(net, i, height)
        below = L.hash_at(net, i, height - 1) if height > 0 else None
    except Exception:      # noqa: BLE001. A node that does not answer has no reading; the judge names it
        return None
    hdr = read_block_header(net, i, height)
    if hdr is None:
        return None
    return {"hash": hsh, "version": hdr["version"], "height": hdr["height"], "body_root": hdr["body_root"], "note_root": hdr["note_root"],
            "prev_hash": hdr["prev_hash"], "linked": linked(hdr, below)}


def read_all(L, net, nodes: list[int], heights: list[int]) -> dict:
    return {n: {h: r for h in heights if (r := read_at(L, net, n, h)) is not None} for n in nodes}


def say(L, msg: str) -> None:
    L.say(f"[list-activation] {msg}")


def armed_height(net) -> int:
    """H as the NODES were armed with it: read from node 0's own start.sh, never from this script's belief."""
    text = (Path(net.nodes[0]["dir"]) / "start.sh").read_text()
    for ln in text.splitlines():
        if ln.startswith("export AGC_LOCALNET_LIST7_HEIGHT="):
            return int(ln.split("=", 1)[1].strip().strip("'\""))
    raise ValueError("no AGC_LOCALNET_LIST7_HEIGHT in node 0's start.sh: the network was not started armed (run the leg through list_activation_e2e.py)")


def run(a, net, res: dict, L) -> None:
    """The leg. A Fail (from the agc_live module) is a red; the liveness checks run after it returns (the decorator)."""
    A = L.A
    Fail = L.Fail
    t_start = time.monotonic()
    if net.n != CFG["nodes"]:
        raise Fail(f"list-activation is a TEN-node drill; this network has {net.n} nodes")
    try:
        H = armed_height(net)
    except ValueError as e:
        raise Fail(str(e)) from e
    s = schedule(H)
    bad = plan_problems({**plan(), "schedule": s, "up_environment": {**UP_ENV, "AGC_LOCALNET_LIST7_HEIGHT": str(H)}})
    if bad:
        raise Fail("the schedule for the armed H is not sound: " + "; ".join(bad))
    tip = L.require_single_tip(net, "start", timeout=60)
    if tip["height"] != 0:
        raise Fail(f"list-activation needs a FRESH network at height 0, not {tip['height']}")
    L.require_healthy(net)
    first, second = net.half("a"), net.half("b")
    miners_a, miners_b = net.miners_in(first), net.miners_in(second)
    if not miners_a or not miners_b:
        raise Fail(f"each half needs a miner: halves {first} | {second}, miners {net.miners}")
    try:
        e_node, l_node = pick_victims(net.n, net.miners)
    except ValueError as e:
        raise Fail(str(e)) from e
    res.update({"H": H, "schedule": s, "victims": {"E_killed_before_H": e_node, "L_killed_at_H_minus_1": l_node}, "halves": {"first": first, "second": second},
                "miners": {"first": miners_a[0], "second": miners_b[0]}, "times": {}, "armed_from": "node 0's own start.sh"})
    parts: dict = {}
    res["parts"] = {}

    def keep(name: str, v: tuple[str, list[str]], extra: dict | None = None) -> None:
        parts[name] = v
        res["parts"][name] = {"verdict": v[0], "reasons": v[1], **(extra or {})}

    def timed(name: str) -> None:
        res["times"][name] = round(time.monotonic() - t_start, 1)

    say(L, f"H={H}: {net.n} nodes; E=node {e_node} killed at {s['early_kill_at']}, partition {first} | {second} at {s['partition_at']}, L=node {l_node} killed at {s['late_kill_at']}; checked heights {s['checked']}")
    # ---- 1. mine to the early kill; all ten agree on the version-0 chain
    rows = L.mine(net, miners_a[0], s["early_kill_at"])
    tip = L.require_single_tip(net, f"at {s['early_kill_at']}", timeout=a.settle, want=rows[-1]["hash"])
    timed("mined_to_early_kill")
    say(L, f"tip {tip['height']} on all ten ({tip['hash'][:10]})")
    # ---- 2. SIGKILL E, then mine to the partition height on the nine
    pid = A.kill_node(net, e_node)
    res["early_kill"] = {"node": e_node, "pid": pid, "at_tip": s["early_kill_at"]}
    live = [n for n in range(net.n) if n != e_node]
    rows = L.mine(net, miners_a[0], s["partition_at"] - s["early_kill_at"])
    L.require_single_tip(net, f"at {s['partition_at']} (nine nodes)", nodes=live, timeout=a.settle, want=rows[-1]["hash"])
    timed("mined_to_partition")
    # ---- 3. partition: ban every cross-half peer on both sides
    state = {"banned": False}
    try:
        state["banned"] = True
        import concurrent.futures as cf
        pk = net.pk
        with cf.ThreadPoolExecutor(max_workers=net.n) as ex:
            list(ex.map(lambda i: A.node_cmds(net, i, [f"ban-peer {pk(j)} {CFG['ban_s']}" for j in (second if i in first else first)]), live))
        deadline = time.monotonic() + 60
        while True:
            with cf.ThreadPoolExecutor(max_workers=net.n) as ex:
                conns = dict(zip(live, ex.map(lambda i: A.connections(net, i), live)))
            cross = [(i, c["peer"]) for i, cs in conns.items() for c in cs if c["peer"] is not None and ((i in first) != (c["peer"] in first))]
            if not cross:
                break
            if time.monotonic() > deadline:
                raise Fail(f"cross-half connections survived the bans: {cross[:6]}")
            time.sleep(1)
        timed("partitioned")
        out: dict = {}
        import threading

        def half_mine(name: str, miner: int, blocks: int) -> None:
            try:
                out[name] = L.mine(net, miner, blocks)
            except Exception as e:      # noqa: BLE001
                out[name + "_err"] = f"{type(e).__name__}: {e}"
        ths = [threading.Thread(target=half_mine, args=("a", miners_a[0], CFG["a_mines"]), daemon=True),
               threading.Thread(target=half_mine, args=("b", miners_b[0], CFG["b_mines"]), daemon=True)]
        for th in ths:
            th.start()
        for th in ths:
            th.join()
        for k in ("a_err", "b_err"):
            if out.get(k):
                raise Fail(out[k])
        a_live = [n for n in first if n != e_node]
        b_live = [n for n in second]
        ta = L.require_single_tip(net, "first half (cut)", nodes=a_live, timeout=60, want=out["a"][-1]["hash"])
        tb = L.require_single_tip(net, "second half (cut)", nodes=b_live, timeout=60, want=out["b"][-1]["hash"])
        res["diverged"] = {"first": {"height": ta["height"], "hash": ta["hash"]}, "second": {"height": tb["height"], "hash": tb["hash"]}}
        if (ta["height"], tb["height"]) != (s["a_tip"], s["b_tip"]):
            raise Fail(f"the halves are at {ta['height']} and {tb['height']}, the schedule says {s['a_tip']} and {s['b_tip']}")
        # ---- 4. SIGKILL L at its half's tip H-1, after reading what each half holds
        a_heights = [h for h in s["checked"] if h <= s["a_tip"]]
        b_heights = [h for h in s["checked"] if h <= s["b_tip"]]
        ra, rb = read_all(L, net, a_live, a_heights + [s["partition_at"] + 1]), read_all(L, net, b_live, b_heights + [s["partition_at"] + 1])
        keep("partition", judge_partition(ra, rb, H, s["partition_at"], a_live, b_live, a_heights, b_heights),
             {"first_half_readings": ra, "second_half_readings": rb, "first_half_tip": ta, "second_half_tip": tb})
        pid = A.kill_node(net, l_node)
        res["late_kill"] = {"node": l_node, "pid": pid, "at_its_halfs_tip": tb["height"]}
        timed("late_kill")
        # ---- 5. heal: lift the bans on every live node
        t_heal = time.monotonic()
        live2 = [n for n in range(net.n) if n not in (e_node, l_node)]
        with cf.ThreadPoolExecutor(max_workers=net.n) as ex:
            list(ex.map(lambda i: A.node_cmds(net, i, ["unban-all-peers"]), live2))
        state["banned"] = False
        dialled = False
        while True:
            ok, t, _ = L.wait_single_tip(net, nodes=live2, timeout=5, stable=1.0, want=out["a"][-1]["hash"])
            if ok:
                break
            if time.monotonic() - t_heal > CFG["dial_after_s"] and not dialled:
                for i in first[:2]:
                    for j in second[:2]:
                        if i in live2 and j in live2:
                            A.node_cmds(net, i, [f"dial-peer {pk(j)}"])
                dialled = True
            if time.monotonic() - t_heal > CFG["heal_timeout_s"]:
                raise Fail(f"no convergence on the first half's chain {CFG['heal_timeout_s']} s after the heal: {L.fmt(t)}")
        res["heal"] = {"seconds": round(time.monotonic() - t_heal, 1), "dialled_across_the_cut": dialled, "on": out["a"][-1]["hash"], "height": s["a_tip"]}
        timed("healed")
    finally:
        if state["banned"]:      # a red between the bans and the heal must not leave the network cut
            A.shield_cleanup()
            for i in range(net.n):
                try:
                    A.node_cmds(net, i, ["unban-all-peers"])
                except Exception:      # noqa: BLE001
                    pass
    # ---- 6. restart E and L at network tip >= H+1: each must take the chain ACROSS H
    after_restart: dict = {}
    for name, node in (("E", e_node), ("L", l_node)):
        t0 = time.monotonic()
        A.start_node(net, node)
        try:
            A.node_cmds(net, node, ["unban-all-peers"], timeout=120)      # the standing file may restore the bans it held when it was killed
        except (Fail, OSError, TimeoutError):
            pass
        # E comes back while L is still down on purpose: wait only for the nodes that run.
        up = [i for i in range(net.n) if not (name == "E" and i == l_node)]
        ok, t, _ = L.wait_single_tip(net, up, timeout=CFG["restart_sync_s"], stable=1.0, want=out["a"][-1]["hash"])
        after_restart[name] = {"node": node, "seconds_to_the_chain": round(time.monotonic() - t0, 1), "reached": ok, "tips": L.fmt(t)}
        if not ok:
            raise Fail(f"node {node} ({name}) did not reach the first half's tip within {CFG['restart_sync_s']} s of its restart: {L.fmt(t)}")
        say(L, f"node {node} ({name}) restarted and is on the chain at tip {s['a_tip']} after {after_restart[name]['seconds_to_the_chain']} s")
    res["restarts"] = after_restart
    timed("restarted")
    keep("restarts", ("pass", []), {"after_restart": after_restart})
    # ---- 7. mine on, then read every node at the checked heights
    rows = L.mine(net, miners_a[0], CFG["after_restart_blocks"])
    final = L.require_single_tip(net, "final", timeout=a.settle, want=rows[-1]["hash"])
    if final["height"] != s["final_tip"]:
        raise Fail(f"the final tip is {final['height']}, the schedule says {s['final_tip']}")
    L.require_healthy(net)
    readings = read_all(L, net, list(range(net.n)), s["checked"])
    keep("after_heal", judge_heights(readings, H, s["checked"], list(range(net.n))), {"readings": {str(n): {str(h): r for h, r in d.items()} for n, d in readings.items()}})
    timed("read_checked_heights")
    v, why = verdict(parts)
    res["list_activation_verdict"] = {"verdict": v, "reasons": why, "by": "the pure judges of list_activation_e2e.py over each node's own bytes; never this prose"}
    res["final_tip"] = {"height": final["height"], "hash": final["hash"]}
    if v != "pass":
        raise Fail("list-activation is RED: " + " | ".join(why[:6]))
    say(L, f"PASS (before the liveness checks): all ten nodes agree at heights {s['checked']}, versions 0 below {H} and 1 from it, across two restarts and a partition healed across H")


# ---------------------------------------------------------------------------------------------------------------------------------------------
# the driver (OWED)
# ---------------------------------------------------------------------------------------------------------------------------------------------
def git(*args: str) -> str:
    return subprocess.run(["git", "-C", str(REPO), *args], capture_output=True, text=True).stdout.strip()


def free_mb() -> int:
    for ln in Path("/proc/meminfo").read_text().splitlines():
        if ln.startswith("MemAvailable:"):
            return int(ln.split()[1]) // 1024
    return 0


def drive(build: bool) -> int:
    import os
    if free_mb() < CFG["min_free_mb"]:
        print(f"list_activation_e2e: only {free_mb()} MB available, the leg needs {CFG['min_free_mb']}: not run", file=sys.stderr)
        return 2
    env = {**os.environ, **UP_ENV}
    if not build:
        env.pop("AGC_CARGO_FLAGS")
    started = time.time()
    t0 = time.strftime("%Y-%m-%d %H:%M:%S %z")
    down = [str(HERE / "down.sh"), "--quiet"]
    subprocess.run(down, cwd=REPO, check=False)
    code, tail = 2, ""
    try:
        up = subprocess.run([str(HERE / "up.sh"), "--nodes", str(CFG["nodes"]), "--monero", "regtest"] + (["--build"] if build else []), cwd=REPO, env=env, capture_output=True,
                            text=True, timeout=3600)
        if up.returncode != 0:
            tail = f"up.sh failed: {up.stderr[-400:]}"
        else:
            r = subprocess.run([sys.executable, str(HERE / "agc_live.py"), LEG], cwd=REPO, env=env, capture_output=True, text=True, timeout=4 * 3600)
            code, tail = r.returncode, (r.stdout + r.stderr)[-1200:]
    finally:
        subprocess.run(down, cwd=REPO, check=False)
    run_dir = Path(os.environ.get("AGC_TESTNET_RUN", REPO / "testnet" / "run"))
    found = sorted((p for p in (run_dir / "results").glob("list_activation_18_18-*.json") if p.stat().st_mtime >= started), key=lambda p: p.stat().st_mtime)
    try:
        doc = json.loads(found[-1].read_text()) if found else {}
    except (OSError, ValueError):                       # an unreadable result is a failed leg, never a crash after down.sh
        doc = {}
    green = code == 0 and doc.get("verdict") == "PASS" and doc.get("liveness_verdict") == "pass" and doc.get("list_activation", {}).get("list_activation_verdict", {}).get("verdict") == "pass"
    out = {"leg": LEG, "story": "18.18", "started": t0, "repo_head": git("rev-parse", "HEAD"), "tree_dirty": bool(git("status", "--porcelain", "--", "node", "testnet/scripts")),
           "machine": platform.node(), "kernel": platform.release(), "pass_condition_before_run": plan()["pass_condition"], "exit_code": code,
           "verdict": "pass" if green else ("not_run" if not doc else "fail"), "verdict_by": "agc_live.py list-activation: its pure judges and the six liveness checks; this file copies",
           "output_tail": tail, "result": doc,
           "scope": "Loopback, one operator, LocalNet only: agreement, never propagation. [CANDIDATE]; nothing here clears I-9. EA-11 stays ADDRESSED until this verdict is a pass."}
    RESULTS.mkdir(parents=True, exist_ok=True)
    (RESULTS / RESULT_FILE).write_text(json.dumps(out, indent=1, default=str) + "\n")
    print(f"list_activation_e2e: {out['verdict']} (exit {code}); {RESULTS / RESULT_FILE}")
    return 0 if green else 1


def main() -> int:
    ap = argparse.ArgumentParser(description=__doc__, formatter_class=argparse.RawDescriptionHelpFormatter)
    ap.add_argument("--plan", action="store_true", help="print the leg and start nothing")
    ap.add_argument("--json", action="store_true", help="with --plan: one JSON document")
    ap.add_argument("--no-build", action="store_true", help="the run: use the binaries already built (they must carry the test-list7 feature: up.sh refuses a binary without its marker)")
    a = ap.parse_args()
    p = plan()
    bad = plan_problems(p)
    if bad:
        print("list_activation_e2e: " + "; ".join(bad), file=sys.stderr)
        return 2
    if a.plan:
        print_plan(p, a.json)
        return 0
    return drive(build=not a.no_build)


if __name__ == "__main__":
    sys.exit(main())
