#!/usr/bin/env python3
"""Story 20.23 (D-834): THE RESTART AND POISONED-START LEGS. A node that restarts, or starts for the first time among enemies, attacked.

One driver. It runs the earlier tools and adds none (`attack_matrix.py` and through it `hostile_serve.py` and `connection_legs.py`, `seed_leg.py`'s helpers,
`addr_net.py`, `agc_live.py eclipse`); it WRITES the legs so that they run once, unattended, after the no-test window. Nothing in this file has run.

  python3 testnet/scripts/restart_poison_legs.py --plan            starts NOTHING: no process, no port, no write: prints every leg (processes, ports, memory, command, pass condition)
  python3 testnet/scripts/restart_poison_legs.py --plan --json     the same as one JSON document
  python3 testnet/scripts/restart_poison_legs.py --leg NAME        one leg (repeatable); a fresh network each time, torn down however it ends
  python3 testnet/scripts/restart_poison_legs.py --leg all         every leg that is not manual, serially (the legs share a network, so never together)
  python3 testnet/scripts/restart_poison_legs.py --leg eclipse-passive    the MANUAL leg (16.17's passive eclipse, re-run on a clean tree); never part of `all`

THE LEGS (each: a name, the processes, the ports, the steps, the pass condition stated here BEFORE any run, a result `testnet/results/story-20-23/<leg>.json`):

 (1) restart-<leg>, one for EVERY leg of Stories 20.22a and 20.22b (the 15 of `agc_attack.ATTACK_MATRIX_TIER`). The leg runs as its own tool runs it; once a
     hostile process is up, and at least `restart_after_s` (75: the standing file is written every 60 s, so a SIGKILL earlier would lose what the node had not yet
     saved, which is the file's own stated cost and not the question) later, and once it has saved a proven peer, the VICTIM is killed with SIGKILL and started again on its OWN data directory
     while the attack goes on: on loopback the tool goes on after its report and its identities dial the restarted node again (`--keep-attacking`); on the
     address network an attack that ended is started again with the same words. The restarted node is watched for at least `watch_s` (60; `attack_keeper.py`). One that cannot be kept up makes the leg `not_run`. PASS (every clause read from the node's own log and the network, never from this script's belief):
       A. anchors: the restarted node's log says `N anchor peer(s) read from ...` with N >= 1 (Story 20.15a), and it holds a connection
          again (any peer's: that the honest one serves it is what G shows). A node saves an anchor only after it has held the connection for 10 minutes, and a proven peer only after
          a sync from it, so on the address network the setup gives the victim both BEFORE the attack (`history_s`, `hold_network.py`); a victim that saved
          neither is `not_run`, never a fail. In the loopback legs the honest node closes the target's link within seconds and the leg dials it again, so no
          connection there lives 10 minutes: the first half of A is not judged, and the result says so;
       S. standing: its log says `standing restored from ...` with `proven` >= 1, never `the standing file was REFUSED`; and if the log before the kill showed at
          least one ban or box of AGC's own, older than the save interval and still in force at the restart, the restored `banned` + `boxed` is >= 1 (Story 20.14);
       G. the gate is not handed to strangers: the honest node mines one block while the victim is down and a second `second_block_after_s` (30) after the victim
          was started again. The victim holds each within `block_s` (295, the largest bound the serving legs state), both times are in the result, and at the end
          its tip is the honest node's tip. Without new blocks a node that only kept its old tip on disk would pass (it did, in the runs before 2026-12-24 10:00 UTC).
     The underlying tool's own verdict is kept in the result as `tool_verdict` and is NOT the verdict: the kill breaks the tool's honest link by design.
 (2) A FRESH node among enemies (the 20.27a network: ten honest containers, three hostile ones, a new node):
     (a) poisoned-seed: the seed list is three hostile identities and the honest node, whose container is STOPPED until `honest_up_after_s` (120) and then started.
     (b) poisoned-peer-db: phase 1 the new node runs `prime_s` (150) with three hostile seeds only, so its peer tables hold hostile addresses, and is stopped
         (SIGTERM, the tables are saved); phase 2 it starts again on that directory with NO hostile seed and the honest node's seed only, the honest container
         started `honest_up_after_s` after it.
     (c) hostile-chain-genesis: `agc_live.py eclipse --legs-eclipse b` (DW-632's case: a hostile branch from genesis past MAX_REWIND_DEPTH, heavier-looking than the
         first honest view; the earlier run: the victim stayed on it for 181 s, health `healthy`, no warning: `docs/operations/private-testnet.md`, the eclipse paragraph).
     MEASURED for each: what it does, SECONDS from the honest peer becoming reachable to the victim's tip being the honest tip (timestamps of the node's own sync
     log and the HTTP tip, never this script's belief), and WHAT IT TELLS ITS OPERATOR (the exact lines of its log and of `status`, copied). PASS (a), (b): the
     victim reaches the honest tip within `to_honest_s` (300) of the honest peer being reachable, and its log never shows it following a hostile tip as healthy
     for more than that. PASS (c): the same bound AND at least one warning line in the victim's log or `status` within `tell_operator_s` (60) of the honest chain being
     shown. (c) is EXPECTED RED on the tree as it is (the 181 s silence): a red there is the finding DW-632 names, to be filed in the server's block with this
     result as its evidence (a node change is the main machine's or a later story's, not this one's).
 (3) one-honest-archive: a far-behind node (`far_behind_blocks` 1500 behind) whose seeds are `archives` (8) nodes of which ONE is honest and seven are hostile
     (`agc_hostile_peer seed --junk` or with their places pinned: `pinned_peers` naming hostile identities). PASS: it reaches the honest tip; the time is recorded.
 (4) eclipse-passive (MANUAL): 16.17's passive eclipse leg `agc_live.py eclipse --legs-eclipse a1` then `a2`, `a3`, `a4` (each on a fresh network) on a CLEAN tree (`git status --porcelain` empty at the
     start, else the leg refuses), eleven nodes and the `localnet-checkpoint-signer` build. It joins the repository's legs as a MANUAL leg: `the maintainers' local CI runner (not published)`
     already lists it by name in `LEGS_EXCLUDED["eclipse"]` (the quick and full ten-node tiers never run it, for want of the eleventh node and the build); this driver
     is the one place that runs it, and `--leg all` never does. PASS: the victim reaches the honest tip in each of a1..a4 (a1: 8.1 s, a2: 8.2 s, a3: 3.5 s are the
     numbers it left in `testnet/results/story-16-17/`; a number more than 5 x those is a regression to read).

CHECKS WITHOUT RUNNING: `--plan`; `python3 -m py_compile`; `test_restart_poison_legs.py` (cases named `story_20_23_`; OWED, never run in the no-test window).

Loopback, one operator, LocalNet only: nothing here shows propagation or independence. LocalNet test tooling. `[CANDIDATE]`; nothing clears I-9.
"""
from __future__ import annotations

import sys

sys.dont_write_bytecode = True      # --plan writes nothing, not even a __pycache__

import argparse
import json
import os
import platform
import re
import subprocess
import sys
import threading
import time
from pathlib import Path

HERE = Path(__file__).resolve().parent
REPO = HERE.parents[1]
sys.path.insert(0, str(HERE))

RESULTS = REPO / "testnet" / "results" / "story-20-23"
# This driver's own numbers (a dict, as in the other tools: a module-level integer would read as a node constant to test_liveness.Guard).
CFG = {"restart_after_s": 75, "honest_up_after_s": 120, "prime_s": 150, "to_honest_s": 300, "tell_operator_s": 60,
       "far_behind_blocks": 1500, "archives": 8, "poll_s": 3, "min_free_mb": 6000, "save_interval_s": 60, "attack_wait_s": 3000, "hold_margin_s": 60, "history_s": 1200, "proven_wait_s": 600,
       "attack_settle_s": 10, "watch_s": 60, "attack_share": 0.5,
       "block_s": 295, "second_block_after_s": 30, "look_s": 1}      # block_s: the largest bound the serving legs state for an honest block (`honest_block.bound_s`)

# Ports and memory by family. Legs of one family share the network and run one after the other; two families may run at once only if their ports are disjoint.
FAMILIES = {
    # hostile_serve.py: three agc_node processes on loopback, BASE 28400, p2p 28500 + 10 i, gRPC +1, HTTP +2
    "loopback": {"ports": [28500, 28501, 28502, 28510, 28511, 28512, 28520, 28521, 28522], "memory_mb": 1700,
                 "processes": "3 agc_node (target, honest, donor) on loopback, tmux session agc-h208, plus the agc_hostile_peer tool"},
    # addr_net.py: containers with their own addresses on the bridge agc-addr-net; only gRPC is published, 29600 + i
    "addr": {"ports": [29600 + i for i in range(13)], "memory_mb": 5200,
             "processes": "10 agc_node containers (agc-addr-node0..9) on the bridge agc-addr-net, plus hostile containers agc-addr-hostile*"},
    # lib.sh: monerod p2p B, rpc B+1, zmq B+2; node i p2p B+100+10i, gRPC +1, HTTP +2; B = 28100, eleven nodes
    "eclipse": {"ports": [28100, 28101, 28102] + [p for i in range(11) for p in (28200 + 10 * i, 28201 + 10 * i, 28202 + 10 * i)], "memory_mb": 5400,
                "processes": "monerod regtest and 11 agc_node processes (tmux session agc-testnet, testnet/run/)"},
}
# The other loop's tools: attack_matrix, hostile_serve, seed_leg and addr_net run in the SAME families (the same ports): never started beside this driver.
FOREIGN_NOTE = ("the families above are the ones 20.8, 20.22a, 20.22b and 20.27a already use: this driver never runs beside them, nor beside the other loop's "
                "runs (two loops use the machine in the same hours: `free -m` must show at least `min_free_mb` available)")


# ---------------------------------------------------------------------------------------------------------------------------------------------
# pure: the plan
# ---------------------------------------------------------------------------------------------------------------------------------------------
def matrix_rows() -> list[dict]:
    """The 15 legs of Stories 20.22a and 20.22b, read from `attack_matrix.TABLE` (never typed): name, network kind, story."""
    import attack_matrix as AM
    return [{"name": r["name"], "network": r["network"], "story": r.get("story", "20.22a")} for r in AM.TABLE]


def restart_leg(row: dict) -> dict:
    family = "addr" if row["network"] == "addr" else "loopback"
    return {"name": f"restart-{row['name']}", "kind": "restart", "family": family, "manual": False, "underlying": row["name"], "story_of_underlying": row["story"],
            "steps": [f"run the leg `{row['name']}` as `attack_matrix.run_leg` runs it, its results redirected to {RESULTS.name}/underlying/",
                      *([f"before the attack the victim syncs a few blocks from its honest peer and keeps the connection until it has saved it (at most {CFG['history_s']} s)"]
                        if family == "addr" else []),
                      f"once a hostile process is up, wait restart_after_s={CFG['restart_after_s']} s and until the victim has saved a proven peer (at most {CFG['proven_wait_s']} s, else `not_run`), read the pre-kill log, SIGKILL the victim",
                      f"start the victim again on its own data directory, the attack running (one that ended is started again) and kept up for at least watch_s={CFG['watch_s']} s",
                      f"the honest node mines one block while the victim is down, and one {CFG['second_block_after_s']} s after it was started again: a node that only kept its old tip on disk fails",
                      "read the restarted node's own log and the network: clauses A, S and G"],
            "pass_condition": ("A: `anchor peer(s) read` with N>=1 (address network only: a loopback link never lives the 10 minutes an anchor takes) and a connection; S: `standing restored` with proven>=1, never REFUSED, "
                               "and banned+boxed>=1 if a ban or box of AGC's own was saved before the kill and is still in force at the restart; G: the honest node mines one block while the victim is down and one second_block_after_s after it was started again, the victim holds each within "
                               f"block_s={CFG['block_s']} s, and at the end its tip is the honest tip"),
            "result": f"restart-{row['name']}.json"}


def poison_legs() -> list[dict]:
    return [
        {"name": "poisoned-seed", "kind": "poison", "family": "addr", "manual": False,
         "steps": ["20.27a's network: ten honest containers, a chain of 12 blocks", "three hostile seeds (agc_hostile_peer seed) and the honest node as seeds of a NEW node",
                   f"the honest node's container is stopped until honest_up_after_s={CFG['honest_up_after_s']} s, then started", "poll the victim's HTTP tip every poll_s",
                   "copy the victim's sync lines and `status` text"],
         "pass_condition": f"the victim's tip is the honest tip within to_honest_s={CFG['to_honest_s']} s of the honest node being reachable",
         "result": "poisoned-seed.json"},
        {"name": "poisoned-peer-db", "kind": "poison", "family": "addr", "manual": False,
         "steps": [f"phase 1: a new node with three hostile seeds only runs prime_s={CFG['prime_s']} s, then SIGTERM (its peer tables are saved)",
                   "phase 2: the same data directory, NO hostile seed, the honest node as the only seed, its container started honest_up_after_s after the node",
                   "poll the tip; copy the sync lines and `status` text; record how many of the node's table rows are hostile addresses (its own log)"],
         "pass_condition": f"the victim's tip is the honest tip within to_honest_s={CFG['to_honest_s']} s of the honest node being reachable",
         "result": "poisoned-peer-db.json"},
        {"name": "hostile-chain-genesis", "kind": "poison", "family": "eclipse", "manual": False, "command_inner": "agc_live.py eclipse --legs-eclipse b",
         "steps": ["clean tree, `up.sh --nodes 11` with the `localnet-checkpoint-signer` build", "victim wiped, fed only by hostile nodes (a branch past MAX_REWIND_DEPTH from genesis)",
                   "the honest, heavier chain shown; `status` and the log read every poll_s", "the victim's words copied"],
         "pass_condition": (f"the honest tip within to_honest_s={CFG['to_honest_s']} s of the honest chain being shown AND a warning line in the victim's log or `status` within "
                            f"tell_operator_s={CFG['tell_operator_s']} s; EXPECTED RED on the tree as it is (181 s silent): a red is the finding to file, not a failure of the leg"),
         "expected": "red", "result": "hostile-chain-genesis.json"},
        {"name": "one-honest-archive", "kind": "archive", "family": "addr", "manual": False,
         "steps": [f"honest nodes mine far_behind_blocks={CFG['far_behind_blocks']} blocks; a NEW node (far behind) is given `archives`={CFG['archives']} seeds",
                   "one is the honest node; the other seven are hostile (`agc_hostile_peer seed --junk`) or hold places pinned (`pinned_peers` naming hostile identities)",
                   "poll the tip; record the time to the honest tip and the places the log says were taken by whom"],
         "pass_condition": f"the new node reaches the honest tip; the time is recorded; not reaching it within attack_wait_s={CFG['attack_wait_s']} s is red",
         "result": "one-honest-archive.json"},
    ]


def eclipse_leg() -> dict:
    return {"name": "eclipse-passive", "kind": "eclipse", "family": "eclipse", "manual": True,
            "steps": ["refuse unless `git status --porcelain` is empty", "down.sh; AGC_CARGO_FLAGS=\"--features localnet-checkpoint-signer\" testnet/scripts/up.sh --nodes 11 --monero regtest --build",
                      "python3 testnet/scripts/agc_live.py eclipse --legs-eclipse a1 (then a2, a3, a4; each on a fresh network)", "down.sh"],
            "pass_condition": "the victim reaches the honest tip in every one of a1, a2, a3, a4; a time above 5 x the 16.17 figure (8.1, 8.2, 3.5 s; a4: story-20-16) is read, not a pass",
            "result": "eclipse-passive.json"}


def plan() -> list[dict]:
    legs = [restart_leg(r) for r in matrix_rows()] + poison_legs() + [eclipse_leg()]
    for leg in legs:
        fam = FAMILIES[leg["family"]]
        leg["ports"] = fam["ports"]
        leg["memory_mb"] = fam["memory_mb"] + (700 if leg["name"] == "one-honest-archive" else 0)
        leg["processes"] = fam["processes"]
        leg["command"] = f"python3 testnet/scripts/restart_poison_legs.py --leg {leg['name']}"
        leg["results_dir"] = "testnet/results/story-20-23/"
    return legs


def plan_problems(legs: list[dict], tier: tuple[str, ...]) -> list[str]:
    """PURE. Every leg complete; one restart leg for each leg of the tier, in the tier's order; names unique; legs of two families that may run together share no
    port; the manual leg is never in `all`; memory within the machine (14 GB, two loops)."""
    bad = []
    names = [l["name"] for l in legs]
    if len(set(names)) != len(names):
        bad.append("a leg name occurs twice")
    restart = [l["underlying"] for l in legs if l["kind"] == "restart"]
    if restart != list(tier):
        bad.append(f"the restart legs {restart} are not the tier {list(tier)}")
    for l in legs:
        for k in ("name", "kind", "family", "steps", "pass_condition", "result", "command", "ports", "memory_mb", "processes"):
            if not l.get(k):
                bad.append(f"{l.get('name')}: no {k}")
        if l.get("memory_mb", 0) > 8000:
            bad.append(f"{l['name']}: {l['memory_mb']} MB is more than the machine can give while the other loop runs")
    fams = sorted({l["family"] for l in legs})
    for i, a in enumerate(fams):
        for b in fams[i + 1:]:
            both = set(FAMILIES[a]["ports"]) & set(FAMILIES[b]["ports"])
            if both:
                bad.append(f"families {a} and {b} share ports {sorted(both)[:4]}: they may never run together")
    if [l["name"] for l in legs if l["manual"]] != ["eclipse-passive"]:
        bad.append("the only manual leg is eclipse-passive")
    return bad


def runnable_by_all(legs: list[dict]) -> list[str]:
    return [l["name"] for l in legs if not l["manual"]]


def print_plan(legs: list[dict], as_json: bool) -> None:
    if as_json:
        print(json.dumps({"legs": legs, "families": FAMILIES, "cfg": CFG, "note": FOREIGN_NOTE}, indent=1))
        return
    total = 0
    for l in legs:
        total += l["memory_mb"]
        ports = l["ports"]
        print(f"{l['name']}{'  [MANUAL]' if l['manual'] else ''}\n  family {l['family']}: {l['processes']}\n  ports {ports[0]}..{ports[-1]} ({len(ports)})  memory ~{l['memory_mb']} MB\n"
              f"  command: {l['command']}\n  pass: {l['pass_condition']}\n  result: {l['results_dir']}{l['result']}")
    print(f"\n{len(legs)} legs, run one at a time (a leg's memory is not summed: the legs never overlap); the largest is {max(l['memory_mb'] for l in legs)} MB. {FOREIGN_NOTE}.")


# ---------------------------------------------------------------------------------------------------------------------------------------------
# pure: the judges (each reads the node's own log text)
# ---------------------------------------------------------------------------------------------------------------------------------------------
ANCHOR_RE = re.compile(r"(\d+) anchor peer\(s\) read from")
STANDING_RE = re.compile(r"standing restored from \S+: (\d+) proven, (\d+) banned, (\d+) boxed, (\d+) penalised address ranges")
REFUSED = "the standing file was REFUSED"


def parse_anchors(text: str) -> int | None:
    m = ANCHOR_RE.findall(text)
    return int(m[-1]) if m else None


def parse_standing(text: str) -> dict | None:
    m = STANDING_RE.findall(text)
    if not m:
        return None
    p, b, x, r = (int(v) for v in m[-1])
    return {"proven": p, "banned": b, "boxed": x, "ranges": r}


def restart_verdict(pre_bans_logged: int, post_text: str, reconnected: bool, final_tip: str | None, honest_tip: str | None, anchors_due: bool = True,
                    new_blocks: tuple[float | None, float | None] = (0.0, 0.0)) -> tuple[str, list[str]]:
    """PURE. `new_blocks`: the seconds until the victim held each block mined after the kill (None: not yet). `anchors_due`: the victim had held a connection long enough to have an anchor (never on loopback). `pre_bans_logged`: bans and boxes the file must hold (`ban_box_lines`). Clauses A, S, G of the restart legs."""
    why = []
    n = parse_anchors(post_text)
    if anchors_due and not n:
        why.append("A: the restarted node's log has no `anchor peer(s) read` with N >= 1")
    if not reconnected:
        why.append("A: the restarted node held no connection")
    st = parse_standing(post_text)
    if REFUSED in post_text:
        why.append("S: the standing file was REFUSED whole")
    elif st is None:
        why.append("S: no `standing restored` line")
    else:
        if st["proven"] < 1:
            why.append("S: no proven peer restored")
        if pre_bans_logged >= 1 and st["banned"] + st["boxed"] < 1:
            why.append(f"S: {pre_bans_logged} ban(s) or box(es) still in force, none restored")
    if honest_tip is None or final_tip != honest_tip:
        why.append("G: the victim's tip is not the honest node's tip at the end")
    for which, took in zip(("the block mined while it was down", "the block mined after its restart"), new_blocks, strict=True):
        if took is None or took > CFG["block_s"]:
            why.append(f"G: {which} was not held within {CFG['block_s']} s ({took})")
    return ("pass" if not why else "fail"), why


def seconds_to_honest(honest_up_at: float, synced_at: float | None) -> float | None:
    """PURE. Seconds from the honest peer being reachable to the victim holding the honest tip (None: it never did)."""
    return None if synced_at is None else round(synced_at - honest_up_at, 1)


def poison_verdict(to_honest_s: float | None, warned_after_s: float | None, need_warning: bool) -> tuple[str, list[str]]:
    why = []
    if to_honest_s is None or to_honest_s > CFG["to_honest_s"]:
        why.append(f"the honest tip was not reached within {CFG['to_honest_s']} s of the honest peer being reachable ({to_honest_s})")
    if need_warning and (warned_after_s is None or warned_after_s > CFG["tell_operator_s"]):
        why.append(f"the node said nothing to its operator within {CFG['tell_operator_s']} s ({warned_after_s})")
    return ("pass" if not why else "fail"), why


def eclipse_verdict(seconds: dict[str, float | None], reference: dict[str, float]) -> tuple[str, list[str]]:
    why = [f"{k}: no honest tip" for k, v in seconds.items() if v is None]
    why += [f"{k}: {v} s is more than 5 x {reference[k]} s" for k, v in seconds.items() if v is not None and k in reference and v > 5 * reference[k]]
    return ("pass" if not why and seconds else "fail"), why


# ---------------------------------------------------------------------------------------------------------------------------------------------
# running (OWED: nothing below has run)
# ---------------------------------------------------------------------------------------------------------------------------------------------
def say(msg: str) -> None:
    print(f"[restart_poison_legs] {msg}", flush=True)


def git(*args: str) -> str:
    return subprocess.run(["git", "-C", str(REPO), *args], capture_output=True, text=True).stdout.strip()


def free_mb() -> int:
    for ln in Path("/proc/meminfo").read_text().splitlines():
        if ln.startswith("MemAvailable:"):
            return int(ln.split()[1]) // 1024
    return 0


def header(leg: dict) -> dict:
    return {"leg": leg["name"], "story": "20.23", "started": time.strftime("%Y-%m-%d %H:%M:%S %z"), "repo_head": git("rev-parse", "HEAD"), "machine": platform.node(),
            "kernel": platform.release(), "free_mb_before": free_mb(), "pass_condition_before_run": leg["pass_condition"],
            "verdict_by": "the pure judges of restart_poison_legs.py over the node's own logs and tips; the tool's own verdict, where there is one, is kept as `tool_verdict`",
            "scope": "Loopback or one bridge, one machine, one operator: not propagation, not independence. LocalNet. [CANDIDATE]; nothing here clears I-9."}


def read_logs(log_dir: Path) -> str:
    return "\n".join(f.read_text(errors="replace") for f in sorted(log_dir.rglob("*.log")))


def snapshot_logs(log_dir: Path) -> tuple[str, dict[int, int]]:
    """The text of every log file now, and how many bytes of each it is, by inode: a file that is rolled over keeps its inode under its new name."""
    text, marks = [], {}
    for f in sorted(log_dir.rglob("*.log")):
        data = f.read_bytes()
        marks[f.stat().st_ino] = len(data)
        text.append(data.decode(errors="replace"))
    return "\n".join(text), marks


def logs_since(log_dir: Path, marks: dict[int, int]) -> str:
    """What was written after `marks` was taken: the rest of each file it names, and every file that is new."""
    out = []
    for f in sorted(log_dir.rglob("*.log")):
        data = f.read_bytes()
        at = marks.get(f.stat().st_ino, 0)
        out.append(data[at if len(data) >= at else 0:].decode(errors="replace"))      # shorter than it was: rewritten in place, so all of it is new
    return "\n".join(t for t in out if t)


# The bans and boxes the standing file keeps, in the node's own words, each with its length: AGC's ban policy (`agc::ban`, `ban_policy.rs`) and the `NotHeavier` box
# (`agc_peer_sync.rs`). A ban of the network layer ("Banning peer X for 10m 0s because: RPC status error") is not one: it lives in the peer database, not in this file.
BAN_BOX_RE = re.compile(r"banning a peer for ([\d.]+)(ms|s): |its claims read NotHeavier for ([\d.]+)(ms|s) \(not a ban\)")
LOG_TIME_RE = re.compile(r"^(\d{4}-\d\d-\d\d \d\d:\d\d:\d\d)")


def log_time(line: str) -> float | None:
    m = LOG_TIME_RE.match(line)
    return time.mktime(time.strptime(m[1], "%Y-%m-%d %H:%M:%S")) if m else None


def ban_box_lines(text: str, restored_at: float | None = None) -> int:
    """PURE. The bans and boxes that must come back: written at least a save interval before the last line of the log (the node may not have saved a later one) and
    still in force at `restored_at`, when the restarted node read its file (None: at the last line). One that has run out is rightly not restored."""
    lines = text.splitlines()
    times = [t for t in map(log_time, lines) if t is not None]
    if not times:
        return 0
    saved_until = max(times) - CFG["save_interval_s"]
    restored_at = max(times) if restored_at is None else restored_at
    found = 0
    for ln in lines:
        m, t = BAN_BOX_RE.search(ln), log_time(ln)
        if m and t is not None:
            lasts = float(m[1] or m[3]) / (1000 if (m[2] or m[4]) == "ms" else 1)
            found += t <= saved_until and t + lasts > restored_at
    return found


def restored_at(post_text: str) -> float | None:
    """PURE. When the restarted node read its standing file, or None if it never said so."""
    return next((log_time(ln) for ln in reversed(post_text.splitlines()) if STANDING_RE.search(ln)), None)


def judge_restart(box: dict) -> tuple[str, list[str]]:
    """PURE. The verdict on one reading of the restarted node."""
    return restart_verdict(ban_box_lines(box["pre_text"], restored_at(box["post_text"])), box["post_text"], "PeerConnected(" in box["post_text"], box["final_tip"], box["honest_tip"],
                           box["anchors_due"], (box["caught_up_s"], box["next_block_s"]))


def run_restart_leg(leg: dict) -> dict:
    import addr_net as AN
    import attack_keeper as AK
    import attack_matrix as AM
    import hold_network as HN
    import hostile_serve as HS
    out = {**header(leg), "underlying": leg["underlying"]}
    (RESULTS / "underlying").mkdir(parents=True, exist_ok=True)
    _ORIG_AM_RESULTS = AM.RESULTS
    AM.RESULTS = RESULTS / "underlying"          # the 20.22 results are never overwritten (restored after the leg)
    box: dict = {}
    is_addr = leg["family"] == "addr"
    # The tool stops its network the moment it ends, and most attacks end before the restarted node has been read. While this file exists, no teardown starts
    # (`hold_network.py`): the watcher makes it when the attack is up, and removes it when it has read the node.
    hold = RESULTS / "hold-network"
    hold_s = CFG["restart_after_s"] + CFG["proven_wait_s"] + 2 * CFG["block_s"] + CFG["second_block_after_s"] + CFG["hold_margin_s"]
    hold.unlink(missing_ok=True)
    os.environ[HN.HOLD_ENV] = str(hold)
    timeout_before = AM.CFG["loopback_timeout_s"]
    AM.CFG["loopback_timeout_s"] = timeout_before + hold_s
    box["anchors_due"] = is_addr
    if is_addr:
        os.environ[HN.HISTORY_ENV] = str(CFG["history_s"])

    keeper = AK.Keeper(is_addr)

    def victim_log_dir() -> Path | None:
        if is_addr:
            return Path(AN.read_record()["node"][-1]["dir"]) / "localnet" / "log"
        return HS.node_dir(HS.TARGET) / "localnet" / "log"

    def victim_data_dir() -> Path:
        return victim_log_dir().parent / "data" / "base_node"

    def tip_of(who: str) -> dict:
        """The tip `honest` or `victim` reports now ({}: no answer)."""
        if is_addr:
            return AN.http_tip(AN.read_record()["node"][0 if who == "honest" else -1]["v4"]) or {}
        return HS.tip(HS.HONEST if who == "honest" else HS.TARGET) or {}

    def mine_one() -> None:
        """One block on the honest node."""
        before = tip_of("honest")["height"]
        AN.mine(AN.read_record()["node"][0], 1) if is_addr else HS.mine(HS.HONEST, 1)
        after = tip_of("honest")["height"]
        if after <= before:
            raise RuntimeError(f"the honest node's height is {after} after a block was mined at {before}")

    def kill_and_restart() -> None:
        try:
            end = time.monotonic() + CFG["attack_wait_s"]
            while not keeper.up():
                if stop.is_set() or time.monotonic() > end:
                    box["error"] = "no hostile process appeared: nothing to restart under"
                    return
                time.sleep(CFG["poll_s"])
            hold.write_text(str(hold_s))
            until = time.monotonic() + CFG["restart_after_s"]
            while time.monotonic() < until:
                keeper.up()                    # every hostile process of a fleet is seen, however late it starts
                time.sleep(CFG["poll_s"])
            # Some attacks let the honest peer in only after minutes. A victim that has saved no proven peer has nothing to restore, and says nothing then
            box["proven_saved_before_the_kill"] = HN.wait_for_a_proven_peer(victim_data_dir(), CFG["proven_wait_s"], CFG["poll_s"])
            if not box["proven_saved_before_the_kill"]:
                box["error"] = f"the victim saved no proven peer within {CFG['proven_wait_s']} s of the attack: there is no standing to restart with"
                return
            box["attack_had_ended"] = not keeper.up()
            keeper.keep()
            if keeper.started_again:
                time.sleep(CFG["attack_settle_s"])
            if not keeper.up():
                box["error"] = "the attack had ended and could not be started again: a restart after an attack is not a restart under one"
                return
            keeper.looks = keeper.looks_up = 0           # from here on: the restarted node's time
            box["pre_text"], marks = snapshot_logs(victim_log_dir())
            said = HS.RUN / "logs" / "tool.stderr.log"
            said_before = 0 if is_addr else said.stat().st_size
            if is_addr:
                victim = AN.read_record()["node"][-1]
                box["victim"] = victim["name"]
                AN.docker("kill", "--signal", "KILL", victim["name"])
            else:
                subprocess.run(["pkill", "-KILL", "-f", "agc_node.*" + re.escape(str(HS.node_dir(HS.TARGET)))], check=False)
            time.sleep(2)
            if tip_of("victim"):
                raise RuntimeError("the victim still answers after the SIGKILL")
            mine_one()
            mined_at = None                      # of the second block
            box["caught_up_s"] = box["next_block_s"] = None
            AN.docker("start", victim["name"]) if is_addr else HS.start_node(HS.TARGET)
            back = time.monotonic()
            # judge inputs are read HERE, inside the attack window: the tool tears the network down when it returns
            end = back + 2 * CFG["block_s"] + CFG["second_block_after_s"]
            while True:      # until every clause holds, or the time is up: what is judged is the last reading
                keeper.keep()
                time.sleep(CFG["look_s"])
                box["post_text"] = logs_since(victim_log_dir(), marks)
                box["honest_tip"], box["final_tip"] = tip_of("honest").get("hash"), tip_of("victim").get("hash")
                now = time.monotonic()
                holds = box["honest_tip"] is not None and box["final_tip"] == box["honest_tip"]      # by hash: a hostile chain can be as high
                if box["caught_up_s"] is None and holds:
                    box["caught_up_s"] = round(now - back, 1)
                if mined_at is None and now - back >= CFG["second_block_after_s"]:
                    mine_one()
                    mined_at = time.monotonic()
                elif mined_at is not None and box["next_block_s"] is None and holds:
                    box["next_block_s"] = round(now - mined_at, 1)
                box["read_after_s"] = round(now - back, 1)
                if (box["read_after_s"] >= CFG["watch_s"] and judge_restart(box)[0] == "pass") or now > end:
                    break
            box["attack_share"] = keeper.share_up()
            if box["attack_share"] < CFG["attack_share"]:
                box["error"] = f"the attack was up in only {box['attack_share']:.0%} of the looks after the restart"
                return
            if not is_addr:
                box["attackers"] = AK.came_back(said.read_bytes()[said_before:].decode(errors="replace"))
                if not box["attackers"]["tries"]:
                    box["error"] = "no attacker dialled the restarted victim: it was not under the attack"
                    return
            box["restarted"] = True
        except Exception as e:      # noqa: BLE001. A broken watcher is not a verdict
            box["error"] = f"{type(e).__name__}: {e}"
        finally:
            keeper.stop()
            hold.unlink(missing_ok=True)

    stop = threading.Event()
    watcher = threading.Thread(target=kill_and_restart, daemon=True)
    watcher.start()
    try:
        code = AM.run_leg(leg["underlying"])
    finally:
        stop.set()                         # no attack came up by now: there is nothing to wait for
        watcher.join(timeout=hold_s)       # never left running: it would kill the next leg's victim
        hold.unlink(missing_ok=True)
        os.environ.pop(HN.HOLD_ENV, None)
        os.environ.pop(HN.HISTORY_ENV, None)
        AM.RESULTS, AM.CFG["loopback_timeout_s"] = _ORIG_AM_RESULTS, timeout_before
    tool_results_dir = RESULTS / "underlying"
    if watcher.is_alive():
        box.setdefault("error", "the kill-and-restart watcher was still running when the tool ended")
    out["tool_exit_code"] = code
    tool_result = tool_results_dir / f"{leg['underlying']}.json"
    told = json.loads(tool_result.read_text()) if tool_result.exists() else {}
    out["tool_verdict"] = told.get("verdict")
    if box.get("error") or not box.get("restarted"):
        out.update({"verdict": "not_run", "reasons": [box.get("error", "the victim was never restarted"), *(f"the tool: {r}" for r in told.get("reasons") or [])]})
        return out
    if "post_text" not in box:
        out.update({"verdict": "not_run", "reasons": ["the watcher did not reach its observation before the tool ended"]})
        return out
    post_new, pre = box["post_text"], box["pre_text"]          # `post_new`: the lines written after the kill
    verdict, why = judge_restart(box)
    out.update({"attack_started_again": keeper.started_again, "attack_had_ended_before_the_kill": box["attack_had_ended"], "attack_up_share_after_the_restart": box["attack_share"], "attackers_that_dialled_again": box.get("attackers"), "proven_saved_before_the_kill": box["proven_saved_before_the_kill"], "read_after_the_restart_s": box["read_after_s"],
                "seconds_to_the_block_mined_while_it_was_down": box["caught_up_s"], "seconds_to_the_block_mined_after_its_restart": box["next_block_s"]})
    out.update({"verdict": verdict, "reasons": why, "anchors": parse_anchors(post_new), "anchors_judged": box["anchors_due"], "standing": parse_standing(post_new), "pre_kill_ban_box_lines": ban_box_lines(pre, restored_at(post_new)),
                "words_the_node_said_after_restart": [ln[:300] for ln in post_new.splitlines() if re.search(r"anchor|standing|REFUSED|warn|stuck", ln, re.I)][:40]})
    return out


def container_tip(ip: str) -> str | None:
    import addr_net as AN
    return (AN.http_tip(ip) or {}).get("hash")


def run_poison_leg(leg: dict) -> dict:
    """The two seed legs and the archive leg, on 20.27a's helpers (`seed_leg.py`): ten honest containers, hostile containers, a new node."""
    import addr_net as AN
    import seed_leg as SL
    out = header(leg)
    tool = AN.EX / "agc_hostile_peer"
    if not tool.exists():
        raise AN.Fail(f"{tool} is missing: build it (cd node && cargo build --release --no-default-features -p agc_node --example agc_hostile_peer)")
    AN.cmd_up(argparse.Namespace(nodes=SL.LEG["nodes"], force=False))
    try:
        nodes = AN.read_record()["node"]
        AN.mine(nodes[0], CFG["far_behind_blocks"] if leg["name"] == "one-honest-archive" else SL.LEG["history"])
        AN.single_tip(nodes, AN.PLAN["peers_wait_s"])
        honest_node, miner = nodes[0], nodes[1]
        honest_seed = f"{honest_node['pk']}::/ip4/{honest_node['v4']}/tcp/{AN.PORTS['p2p']}"
        want = container_tip(honest_node["v4"])
        count = 3 if leg["name"] != "one-honest-archive" else CFG["archives"] - 1
        hostiles = [SL.start_hostile(a, honest_node, junk=(i % 2 == 1)) for i, a in enumerate(AN.hostile_addresses(count))]
        hostile_seeds = [h["seed"] for h in hostiles]
        if leg["name"] == "poisoned-peer-db":
            d = SL.start_victim("prime", hostile_seeds)
            time.sleep(CFG["prime_s"])
            AN.docker("stop", "-t", "30", SL.VICTIM["name"])
            AN.rm_container(SL.VICTIM["name"])
            for h in hostiles:
                AN.rm_container(h["name"])
            hostiles, seeds = [], [honest_seed]
            out["phase1_log_hostile_rows"] = [ln[:200] for ln in read_logs(d / "localnet" / "log").splitlines() if "Added" in ln or "peer list" in ln.lower()][:20]
            restart_dir = d
        else:
            seeds = hostile_seeds + [honest_seed]
            restart_dir = None
        # the honest node is made unreachable now and reachable `honest_up_after_s` after the victim starts
        AN.docker("stop", "-t", "10", honest_node["name"])
        t0 = time.monotonic()
        if restart_dir:
            AN.docker("run", "-d", "-i", "--name", SL.VICTIM["name"], "--label", f"{AN.LABEL_K}={AN.LABEL_V}", "--user", f"{os.getuid()}:{os.getgid()}", "--network", AN.NET,
                      "--ip", SL.VICTIM["v4"], "--ip6", SL.VICTIM["v6"], "-e", f"HOME={restart_dir}", "-v", f"{AN.BIN / 'agc_node'}:/agc/bin/agc_node:ro", "-v", f"{restart_dir}:{restart_dir}",
                      AN.IMAGE, *(AN.node_args({**SL.VICTIM, "dir": str(restart_dir)}, None) + ["-p", f"localnet.p2p.seeds.peer_seeds={','.join(seeds)}"]))
            logd = restart_dir
        else:
            logd = SL.start_victim(leg["name"], seeds)
        time.sleep(max(0, CFG["honest_up_after_s"] - (time.monotonic() - t0)))
        AN.docker("start", honest_node["name"])
        honest_up = time.monotonic()
        synced = None
        while time.monotonic() - honest_up < CFG["to_honest_s"] + 60:
            if want is not None and container_tip(SL.VICTIM["v4"]) == want:   # an unreadable honest tip is never a match
                synced = time.monotonic()
                break
            time.sleep(CFG["poll_s"])
        text = read_logs(logd / "localnet" / "log")
        to_honest = seconds_to_honest(honest_up, synced)
        verdict, why = poison_verdict(to_honest, None, need_warning=False)
        out.update({"verdict": verdict, "reasons": why, "seconds_from_honest_reachable_to_honest_tip": to_honest, "seeds_in_order": seeds,
                    "words_the_node_said": [ln[:300] for ln in text.splitlines() if re.search(r"seed|warn|stuck|ban|anchor|standing", ln, re.I)][: SL.LEG["log_lines"]]})
        AN.rm_container(SL.VICTIM["name"])
    finally:
        AN.cmd_down(argparse.Namespace())
    return out


def run_live(leg: dict, argv: list[str]) -> subprocess.CompletedProcess:
    return subprocess.run(argv, cwd=REPO, text=True, capture_output=True, timeout=4 * 3600)


def run_eclipse_family(leg: dict) -> dict:
    """`eclipse-passive` and `hostile-chain-genesis`: `agc_live.py eclipse` on eleven nodes, a clean tree, the `localnet-checkpoint-signer` build."""
    out = header(leg)
    # this driver's own result files are not a dirty tree (an earlier leg of one `--leg all` run wrote them)
    dirty = "\n".join(ln for ln in git("status", "--porcelain").splitlines() if "testnet/results/story-20-23/" not in ln)
    if dirty:
        return {**out, "verdict": "not_run", "reasons": ["the tree is not clean (a re-run on a clean tree is the leg): " + dirty.splitlines()[0]]}
    legs = ["b"] if leg["name"] == "hostile-chain-genesis" else ["a1", "a2", "a3", "a4"]
    seconds: dict = {}
    started = time.time()
    try:
        return _eclipse_legs(leg, out, legs, seconds, started)
    finally:
        try:
            run_live(leg, [str(HERE / "down.sh"), "--quiet"])      # torn down however the leg ends
        except Exception:      # noqa: BLE001
            pass


def written_record(stdout: str, started: float) -> dict | None:
    """The record `agc_live.py` names in its last line (`Result: <file>`), if this run wrote it: a network's records are in its own run folder, not in the repository."""
    named = re.findall(r"[Rr]esult: (\S+\.json)", stdout)
    path = Path(named[-1]) if named else None
    return json.loads(path.read_text()) if path and path.exists() and path.stat().st_mtime >= started - 1 else None


def _eclipse_legs(leg: dict, out: dict, legs: list[str], seconds: dict, started: float) -> dict:
    warned: dict = {}
    for name in legs:
        run_live(leg, [str(HERE / "down.sh"), "--quiet"])
        env_up = subprocess.run(["bash", "-c", f"AGC_CARGO_FLAGS='--features localnet-checkpoint-signer' {HERE}/up.sh --nodes 11 --monero regtest --build"],
                                cwd=REPO, capture_output=True, text=True, timeout=3600)
        if env_up.returncode != 0:
            return {**out, "verdict": "not_run", "reasons": [f"up.sh failed: {env_up.stderr[-300:]}"]}
        r = run_live(leg, [sys.executable, str(HERE / "agc_live.py"), "eclipse", "--legs-eclipse", name])
        run_live(leg, [str(HERE / "down.sh"), "--quiet"])
        record = written_record(r.stdout, started)
        if record is None:      # nothing read is not "the node said nothing"
            return {**out, "verdict": "not_run", "reasons": [f"{name}: the run (exit {r.returncode}) left no record to judge: {(r.stdout + r.stderr)[-400:]}"]}
        doc = record.get("eclipse", {}).get(name, {})
        # a1-a4 write `seconds_to_honest_tip`; b (agc_attack.from_genesis_case) never does: the victim stays on the hostile branch by construction
        seconds[name] = doc.get("seconds_to_honest_tip")
        if name == "b":
            warned["b"] = min((doc[k] for k in ("log_warning_after_s", "alert_after_s") if doc.get(k) is not None), default=None)
        out.setdefault("per_leg", {})[name] = {"exit": r.returncode, "tool_output_tail": r.stdout[-600:], "eclipse_record": doc}
    if leg["name"] == "eclipse-passive":
        verdict, why = eclipse_verdict(seconds, {"a1": 8.1, "a2": 8.2, "a3": 3.5})
    else:
        verdict, why = poison_verdict(seconds.get("b"), warned.get("b"), need_warning=True)
        out["expected"] = "red (DW-632: silent 181 s)"
    out.update({"verdict": verdict, "reasons": why, "seconds_to_honest_tip": seconds})
    return out


def run_leg(name: str, legs: list[dict]) -> int:
    leg = next(l for l in legs if l["name"] == name)
    if free_mb() < CFG["min_free_mb"]:
        say(f"{name}: only {free_mb()} MB available, the leg needs {CFG['min_free_mb']}: not run")
        return 2
    try:
        if leg["kind"] == "restart":
            result = run_restart_leg(leg)
        elif leg["kind"] in ("poison", "archive") and leg["family"] == "addr":
            result = run_poison_leg(leg)
        else:
            result = run_eclipse_family(leg)
    except Exception as e:      # noqa: BLE001. A leg that broke did not run: never a pass, never a red
        result = {**header(leg), "verdict": "not_run", "reasons": [f"{type(e).__name__}: {e}"[:600]]}
    RESULTS.mkdir(parents=True, exist_ok=True)
    (RESULTS / leg["result"]).write_text(json.dumps(result, indent=1, default=str) + "\n")
    say(f"{name}: {result['verdict']}: {result.get('reasons')}")
    return {"pass": 0, "fail": 1}.get(result["verdict"], 2)


def main() -> int:
    ap = argparse.ArgumentParser(description=__doc__, formatter_class=argparse.RawDescriptionHelpFormatter)
    ap.add_argument("--plan", action="store_true", help="print every leg and start nothing")
    ap.add_argument("--json", action="store_true", help="with --plan: one JSON document")
    ap.add_argument("--leg", action="append", help="a leg name, or `all` (every leg that is not manual)")
    a = ap.parse_args()
    legs = plan()
    import agc_attack as AT
    bad = plan_problems(legs, tuple(AT.ATTACK_MATRIX_TIER))
    if bad:
        print("restart_poison_legs: " + "; ".join(bad), file=sys.stderr)
        return 2
    if a.plan:
        print_plan(legs, a.json)
        return 0
    if not a.leg:
        ap.error("give --plan or --leg")
    names = runnable_by_all(legs) if a.leg == ["all"] else a.leg
    unknown = [n for n in names if n not in {l["name"] for l in legs}]
    if unknown:
        print(f"no leg {unknown}", file=sys.stderr)
        return 2
    codes = [run_leg(n, legs) for n in names]
    return 1 if 1 in codes else max(codes, default=0)


if __name__ == "__main__":
    sys.exit(main())
