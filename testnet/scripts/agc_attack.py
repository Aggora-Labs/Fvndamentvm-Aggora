#!/usr/bin/env python3
"""Story 16.17: the ten-node adversarial legs. Loopback proves AGREEMENT UNDER ONE OPERATOR, not propagation and not independence.

  agc_live.py checkpoint-door      the founder checkpoint door: a signed checkpoint on ten nodes, an equivocating pair over a short partition,
                                   a SIGKILL restart, a junk flood and a genuine pending checkpoint (T1 c)
  agc_live.py partition-heal --past-cap
                                   a split deeper than MAX_REWIND_DEPTH: the losing side is EXPECTED to report itself stuck (measured: it did not at LocalNet's constant difficulty, see docs/operations/private-testnet.md 5.12), and the documented repair command
                                   brings each node to the tip, every phase timed (T2; the tail of `_partition` calls `past_cap_recovery`)
  agc_live.py eclipse              one honest peer among nine hostile ones, frozen or not, and DW-632's from-genesis case (T3; needs `up.sh --nodes 11`)

Hostile peers are STOCK `agc_node` binaries: a branch of their own (mined behind bans) and frozen (SIGSTOP) after the victim connected. A peer that lies about
its claimed work needs a patched binary and is NOT built here (the unit test `an_inbound_liar_claiming_u128_max_never_holds_the_gate...` is its evidence).

Every number that is a node constant is READ from the node (`agc_node --print-constants`, via liveness.py), never typed. The pure helpers below carry the unit tests
(test_agc_live.py); the commands need a live network.

Story 20.22a (the ATTACK MATRIX tier, `ATTACK_MATRIX_TIER` below): the gate and stream attacks, one honest peer, run as one documented command that no CI job runs:

  python3 testnet/scripts/attack_matrix.py --all        every leg once; results under testnet/results/story-20-22/
"""
from __future__ import annotations

import concurrent.futures as cf
import json
import os
import re
import secrets
import shutil
import signal
import subprocess
import sys
import threading
import time
from pathlib import Path

sys.path.insert(0, str(Path(__file__).resolve().parent))
import agcnet as A  # noqa: E402
import liveness as LV  # noqa: E402

Fail = A.Fail
say = A.say

SCOPE_SENTENCE = ("Loopback proves agreement under one operator, not propagation and not independence: this is agreement on one machine, not a real network.")
PAST_CAP_MARGIN = 20           # blocks by which the winning half out-mines the losing one
STUCK_PREFIX = "stuck:"


# ---------------------------------------------------------------------------------------------------------------
# pure helpers (unit tested)
# ---------------------------------------------------------------------------------------------------------------
def past_cap_depths(rewind: int, root_window: int, margin: int = PAST_CAP_MARGIN) -> tuple[int, int]:
    """(losing half's blocks, winning half's blocks). The loser mines `rewind + root_window // 2`: strictly past the cap (the node refuses the reorg) and inside the
    retention floor `root_window + rewind` (so the documented `--repair-agc-state` can still reach the fork). The winner mines `margin` more."""
    loser = rewind + root_window // 2
    if not rewind < loser < root_window + rewind:
        raise Fail(f"a root window of {root_window} leaves no depth between the rewind cap {rewind} and the retention floor")
    return loser, loser + margin


def equivocation_expected(x_len: int, y_len: int, parity_percent: int) -> dict:
    """The outcome D-231 §4 and the work-parity rule predict when the founder key signs blocks X and Y at one height on two halves, X's branch `x_len` blocks since
    the fork and Y's `y_len` (LocalNet difficulty is 1, so a branch's work is its length). `work_parity_honours` is `x * 100 >= y * parity`."""
    if not 0 < x_len <= y_len:
        raise Fail(f"an equivocation needs 0 < x_len ({x_len}) <= y_len ({y_len}): Y is the heavier branch")
    honoured = x_len * 100 >= y_len * parity_percent
    return {"x_branch_honoured": honoured, "x_len": x_len, "y_len": y_len, "parity_percent": parity_percent,
            "after_heal": ("A-side nodes keep X's branch (the split D-231 section 4 accepts for a stolen key); recovery is the operator's"
                           if honoured else "every node is on Y's chain; Y's checkpoint replaces X's (replace_runtime) and X's is dropped")}


def classify_submit(rc: int, out: str, err: str) -> dict:
    """What `agc_checkpoint submit` printed: `AGC_CHECKPOINT_ACCEPTED; persisted: true`, or a refusal on stderr. Kept verbatim beside the word."""
    out, err = out.strip(), err.strip()
    m = re.match(r"AGC_CHECKPOINT_([A-Z_]+); persisted: (true|false)", out)
    if rc == 0 and m:
        return {"state": m.group(1), "persisted": m.group(2) == "true", "raw": out}
    return {"state": "REFUSED", "persisted": None, "raw": (err or out)[-400:]}


def flip_signature(wire_hex: str) -> str:
    """A checkpoint with the founder key and a signature that does not verify: it passes the cheap shape check. The last byte is in the SLH-DSA
    half (Story 23.5), so the Ed25519 half still verifies and the node runs both checks before it refuses."""
    b = bytearray(bytes.fromhex(wire_hex))
    b[-1] ^= 0x01
    return b.hex()


def repair_height(log_text: str) -> int | None:
    """The HEIGHT the engine's own error line names (`TO RESYNC: ... run `agc_node --repair-agc-state N` ...`), the LAST one in the log."""
    hits = re.findall(r"TO RESYNC: stop the node, run `agc_node --repair-agc-state (\d+)`", log_text)
    return int(hits[-1]) if hits else None


def resync_from_scratch_named(log_text: str) -> bool:
    """Did the engine say the fork is below what a rewind reaches, and give the resync-from-scratch procedure instead?"""
    return "BELOW WHAT THIS NODE CAN REWIND TO" in log_text


def from_scratch_names_peers(log_text: str) -> bool:
    """Does the LAST from-scratch text of the log (`RESYNC_FROM_SCRATCH`, agc_state/mod.rs) tell the operator to name peers with `force_sync_peers`? (DW-2362)"""
    hits = re.findall(r"BELOW WHAT THIS NODE CAN REWIND TO[^\n]*", log_text)
    return bool(hits) and "force_sync_peers" in hits[-1]


def repair_names_peers(log_text: str) -> bool:
    """Does the LAST `TO RESYNC` text of the log tell the operator to name peers with `force_sync_peers`? Without them a repaired node can sync the losing
    chain again from a companion that is still on it."""
    hits = re.findall(r"TO RESYNC: stop the node[^\n]*", log_text)
    return bool(hits) and "force_sync_peers" in hits[-1]


def below_floor_named(log_text: str) -> tuple[int, int] | None:
    """(fork, floor) of the LAST `THE FORK POINT F IS BELOW WHAT THIS NODE CAN REWIND TO (R)` line, the text `resync_instruction` (agc_state/mod.rs) prints
    when F < R; None when there is none, or when the line names F >= R (then the node must print `TO RESYNC`, and naming the from-scratch text is wrong).
    Story 19.17b's run (2026-12-11): the node's repair floor is the root window's (`RootWindow::rewind_floor`: the oldest kept root plus ROOT_WINDOW_LEN, so
    the tip less MAX_REWIND_DEPTH), so EVERY fork past the cap is below it and the from-scratch procedure is the instruction a stuck node gives (DW-2064)."""
    hits = re.findall(r"THE FORK POINT (\d+) IS BELOW WHAT THIS NODE CAN REWIND TO \((\d+)\)", log_text)
    if not hits:
        return None
    fork, floor = (int(x) for x in hits[-1])
    return (fork, floor) if fork < floor else None


def listed_hashes(text: str) -> set[str]:
    return set(re.findall(r"\b[0-9a-f]{64}\b", text))


def losing_blocks_listed(dry_run: str, losing: list[str], tip_hash: str | None = None) -> dict:
    """Does the dry run list exactly the losing blocks? `losing` are the hashes the losing half mined above the fork. The dry run may also name the tip; anything
    else it lists that is not a losing block, and any losing block it does not list, is reported."""
    got = listed_hashes(dry_run)
    want = set(losing)
    extra = got - want - ({tip_hash} if tip_hash else set())
    return {"listed": len(got & want), "expected": len(want), "missing": len(want - got), "extra": len(extra), "exact": not (want - got) and not extra}


def freeze_plan(hostile: list[int], k: int) -> list[int]:
    """The hostile nodes frozen in a run: the last `k` of them (0 to all of them; with k == len(hostile) the first hostile node is frozen too)."""
    if not 0 <= k <= len(hostile):
        raise Fail(f"cannot freeze {k} of {len(hostile)} hostile nodes")
    return hostile[len(hostile) - k:] if k else []


def eclipse_roles(n: int) -> dict:
    """V (the victim) is the last node, H (the honest peer) node 0, the rest hostile. Needs at least 3 nodes; the story's run is 11."""
    if n < 3:
        raise Fail("the eclipse needs at least 3 nodes (a victim, an honest peer, a hostile one); the story's run is `up.sh --nodes 11`")
    return {"victim": n - 1, "honest": 0, "hostile": list(range(1, n - 1))}


def honest_dependence(reached: bool) -> str:
    return "one honest reachable peer suffices" if reached else "one honest reachable peer did NOT suffice"


def log_lines(text: str, pattern: str, limit: int = 12, ignore_case: bool = False) -> list[str]:
    rx = re.compile(pattern, re.I if ignore_case else 0)
    return [l.strip()[:300] for l in text.splitlines() if rx.search(l)][:limit]


# ---------------------------------------------------------------------------------------------------------------
# tools and nodes
# ---------------------------------------------------------------------------------------------------------------
def L():
    import agc_live  # noqa: PLC0415  (agc_live imports this module lazily, so this import is never circular)
    return agc_live


def tool(name: str) -> Path:
    p = L().BIN / name
    if not p.exists():
        raise Fail(f"{p} is missing: build it with `cargo build --release -p agc_node --bins --features localnet-checkpoint-signer`")
    return p


def run_tool(argv: list[str], timeout: float = 60.0) -> tuple[int, str, str]:
    r = subprocess.run(argv, capture_output=True, text=True, timeout=timeout)
    return r.returncode, r.stdout, r.stderr


def sign_checkpoint(height: int, block_hash: str) -> str:
    rc, out, err = run_tool([str(tool("agc_checkpoint")), "sign", "--network", "localnet", "--localnet-key", "--height", str(height), "--hash", block_hash])
    if rc != 0 or not re.fullmatch(r"[0-9a-f]+", out.strip()):
        raise Fail(f"agc_checkpoint sign failed (a build without --features localnet-checkpoint-signer has no --localnet-key): {err.strip()[-300:]}")
    return out.strip()


def submit_checkpoint(net: A.Net, i: int, wire_hex: str) -> dict:
    rc, out, err = run_tool([str(tool("agc_checkpoint")), "submit", "--grpc", f"127.0.0.1:{net.nodes[i]['grpc']}", wire_hex])
    return classify_submit(rc, out, err) | {"node": i}


def submit_all(net: A.Net, wire_hex: str, nodes: list[int]) -> dict[int, dict]:
    with cf.ThreadPoolExecutor(max_workers=max(1, len(nodes))) as ex:
        return {r["node"]: r for r in ex.map(lambda i: submit_checkpoint(net, i, wire_hex), nodes)}


def words(answers: dict[int, dict]) -> dict[int, str]:
    return {i: r["state"] for i, r in sorted(answers.items())}


def pane_log(net: A.Net, i: int) -> Path:
    return Path(A.RUN) / "logs" / f"{net.nodes[i]['window']}.pane.log"


def log_size(net: A.Net, i: int) -> int:
    p = pane_log(net, i)
    return p.stat().st_size if p.exists() else 0


def log_since(net: A.Net, i: int, offset: int) -> str:
    p = pane_log(net, i)
    if not p.exists():
        return ""
    with open(p, "rb") as f:
        f.seek(offset)
        return f.read().decode("utf-8", "replace")


def _signal_node(net: A.Net, i: int, sig: int) -> int:
    pid = A.node_pid(net, i)
    comm = Path(f"/proc/{pid}/comm").read_text().strip() if Path(f"/proc/{pid}/comm").exists() else ""
    if not comm.startswith("agc_node"):
        raise Fail(f"node {i}: pane pid {pid} is {comm!r}, not agc_node; refusing to signal it")
    os.kill(pid, sig)
    return pid


def freeze_node(net: A.Net, i: int) -> int:
    return _signal_node(net, i, signal.SIGSTOP)


def thaw_node(net: A.Net, i: int) -> int:
    return _signal_node(net, i, signal.SIGCONT)


def stop_node(net: A.Net, i: int, grace: float = 10.0) -> dict:
    """The operator's "stop the node": SIGINT (the node's own ctrl-c shutdown), SIGKILL if it is still there after `grace` seconds. Returns how it ended."""
    t0, at = time.monotonic(), A.wall_stamp()
    pid = _signal_node(net, i, signal.SIGINT)
    A.note_stop(net, i, at)
    how = "SIGINT"
    while not A._gone(pid):
        if time.monotonic() - t0 > grace:
            os.kill(pid, signal.SIGKILL)
            how = "SIGINT, then SIGKILL after the grace"
            time.sleep(0.5)
            if time.monotonic() - t0 > grace + 30:
                raise Fail(f"node {i} (pid {pid}) is still there 30 s after SIGKILL")
            continue
        time.sleep(0.2)
    return {"how": how, "seconds": round(time.monotonic() - t0, 1)}


def node_dir(net: A.Net, i: int) -> Path:
    return Path(net.nodes[i]["dir"])


def wipe_state(net: A.Net, i: int) -> list[str]:
    """RESYNC_FROM_SCRATCH's deletion: the `agc_state` and `agc_blocks` directories beside the node's db (identity and config kept)."""
    base = node_dir(net, i) / "localnet" / "data" / "base_node"
    gone = []
    for d in ("agc_state", "agc_blocks"):
        if (base / d).exists():
            shutil.rmtree(base / d)
            gone.append(d)
    if gone != ["agc_state", "agc_blocks"]:
        raise Fail(f"node {i}: expected to delete agc_state and agc_blocks under {base}, deleted {gone}")
    return gone


def start_with_args(net: A.Net, i: int, extra: list[str]) -> None:
    """Start node i's window with extra arguments after the launcher's own (start.sh ends in `"$@"`)."""
    import shlex
    w = net.nodes[i]["window"]
    A.note_start(i, A.wall_stamp())
    A.tmux(net, "kill-window", "-t", A.wtarget(net, w), check=False)
    A.tmux(net, "new-window", "-d", "-t", f"={net.session}:", "-n", w, "exec bash " + shlex.quote(f"{net.nodes[i]['dir']}/start.sh") + " " + " ".join(shlex.quote(x) for x in extra))
    A.tmux(net, "pipe-pane", "-o", "-t", A.wtarget(net, w), "cat >> " + shlex.quote(f"{A.RUN}/logs/{w}.pane.log"))


def wait_node_tip(net: A.Net, i: int, want: str, timeout: float) -> float | None:
    """Seconds until node i's AGC tip hash is `want`, or None."""
    t0 = time.monotonic()
    while time.monotonic() - t0 < timeout:
        t = L().agc_tip(net, i)
        if t and t["hash"] == want:
            return round(time.monotonic() - t0, 1)
        time.sleep(0.5)
    return None


def wait_first_answer(net: A.Net, i: int, timeout: float = 120.0) -> float | None:
    """Seconds until the restarted node answers its tip AND its pane shows the status line, so a later command to its shell can tell the two views apart."""
    t0 = time.monotonic()
    while time.monotonic() - t0 < timeout:
        if L().agc_tip(net, i) and A.shell_state(A.pane(net, net.nodes[i]["window"], 80)) != "unknown":
            return round(time.monotonic() - t0, 1)
        time.sleep(0.5)
    return None


def ban_between(net: A.Net, side_a: list[int], side_b: list[int]) -> None:
    pairs = [(i, side_b) for i in side_a] + [(j, side_a) for j in side_b]
    with cf.ThreadPoolExecutor(max_workers=min(8, net.n)) as ex:
        list(ex.map(lambda p: A.node_cmds(net, p[0], [f"ban-peer {net.pk(j)} {A.BAN_SECONDS}" for j in p[1]]), pairs))


def wait_no_cross(net: A.Net, side_a: list[int], side_b: list[int], timeout: float = 90.0) -> float:
    t0 = time.monotonic()
    nodes = sorted(set(side_a) | set(side_b))
    while True:
        with cf.ThreadPoolExecutor(max_workers=min(8, len(nodes))) as ex:
            conns = dict(zip(nodes, ex.map(lambda i: A.connections(net, i), nodes)))
        cross = [(i, c["peer"]) for i, cs in conns.items() for c in cs
                 if c["peer"] is not None and ((i in side_a and c["peer"] in side_b) or (i in side_b and c["peer"] in side_a))]
        if not cross:
            return round(time.monotonic() - t0, 1)
        if time.monotonic() - t0 > timeout:
            raise Fail(f"connections survived the bans: {cross[:6]}")
        time.sleep(1)


def unban_all(net: A.Net, nodes: list[int]) -> None:
    for i in nodes:
        A.node_cmds(net, i, ["unban-all-peers"])


def dial(net: A.Net, i: int, targets: list[int]) -> None:
    A.node_cmds(net, i, [f"dial-peer {net.pk(j)}" for j in targets])


def isolated_victim_run(net: A.Net, victim: int, others: list[int]) -> None:
    ban_between(net, [victim], others)
    wait_no_cross(net, [victim], others)


# ---------------------------------------------------------------------------------------------------------------
# T2: the partition past the cap (the tail of agc_live._partition)
# ---------------------------------------------------------------------------------------------------------------
def past_cap_arguments(a) -> tuple[int, int, dict]:
    """Fills `a.blocks_a`/`a.blocks_b` from the constants the node prints (`--print-constants`: what the built binary runs, so an uncommitted edit of a constant file cannot drift from it)."""
    consts = L().require_node_constants()
    a.blocks_a, a.blocks_b = past_cap_depths(consts["MAX_REWIND_DEPTH"], consts["ROOT_WINDOW_LEN"])
    return a.blocks_a, a.blocks_b, consts


def past_cap_recovery(a, net: A.Net, res: dict, half_a: list[int], half_b: list[int], sa: dict, sb: dict, losing_rows: list[dict], h0: int, t_heal: float) -> None:
    lv = L()
    rec = res.setdefault("past_cap", {})
    rec["scope"] = SCOPE_SENTENCE
    rec["losing_blocks"], rec["winning_blocks"] = a.blocks_a, a.blocks_b
    rec["max_rewind_depth"], rec["fork_point"] = lv.REWIND, h0
    ok, _, waited = lv.wait_single_tip(net, half_b, timeout=300, want=sb["hash"], stable=1.0)
    if not ok:
        raise Fail("the winning half did not stay on its own tip after the heal")
    rec["winning_side_settled_s"] = round(waited, 1)
    # 1. do the losing nodes report themselves stuck? (Finding of the first run: on LocalNet, whose difficulty is fixed at 1, they never do: see `stuck_is_reachable`.)
    stuck: dict[int, dict] = {}
    dialled = False
    observed_until = time.monotonic() + a.stuck_timeout
    while len(stuck) < len(half_a) and time.monotonic() < observed_until:
        for i in half_a:
            if i in stuck:
                continue
            t = lv.agc_tip(net, i)
            if t and t["health"].startswith(STUCK_PREFIX):
                stuck[i] = {"seconds_after_heal": round(time.monotonic() - t_heal, 1), "health": t["health"], "tip": t["hash"], "height": t["height"]}
        if not dialled and time.monotonic() - t_heal > a.dial_after:
            say(f"  {a.dial_after:.0f} s after the heal: dialling across the cut")
            for i in half_a[:2]:
                dial(net, i, half_b[:2])
            dialled = True
        time.sleep(1)
    readings = {i: lv.agc_tip(net, i) for i in half_a}
    moved = {i: t for i, t in readings.items() if t and t["hash"] != sa["hash"]}
    if moved:
        raise Fail(f"losing nodes left their own branch: {moved}")
    rec["observed_s"] = round(time.monotonic() - t_heal, 1)
    rec["stuck"] = {str(i): s for i, s in stuck.items()}
    rec["health_at_end"] = {str(i): (t or {}).get("health") for i, t in readings.items()}
    rec["dialled_across_the_cut"] = dialled
    evidence = {}
    for i in half_a:
        text = log_since(net, i, 0)
        evidence[str(i)] = {"peer_sync_warning": len(log_lines(text, r"parts from ours deeper", 10_000)),
                            "engine_cannot_follow_line": len(log_lines(text, r"THIS NODE CANNOT FOLLOW THE HEAVIEST CHAIN", 10_000)),
                            "to_resync_line": len(log_lines(text, r"TO RESYNC", 10_000)), "first_warning": log_lines(text, r"parts from ours deeper", 1)}
    rec["log_evidence"] = evidence
    rec["every_losing_node_stuck"] = len(stuck) == len(half_a)
    say(f"  after {rec['observed_s']} s: {len(stuck)} of {len(half_a)} losing nodes report `stuck:`; all stayed on their own branch; health {rec['health_at_end']}")
    # 2. recovery, per node, by the procedure the node offers
    losing = [r["hash"] for r in losing_rows]
    nodes_rec: dict[str, dict] = {}
    first = True
    for i in half_a:
        if i in stuck:       # the documented command, literally
            nodes_rec[str(i)] = recover_node(net, i, sb["hash"], losing, sa["hash"], t_heal, a, half_b[:2])
            say(f"  node {i}: {'repaired to ' + str(nodes_rec[str(i)]['repair_height']) if nodes_rec[str(i)].get('repair_height') is not None else 'resynced from scratch (as it named)'}"
                f" and on the winning tip, {nodes_rec[str(i)]['operator_total_s']} s from stop to tip")
        else:                # NOT stuck: the documented command refuses (shown once, on the first node), so the way back is the from-scratch procedure
            nodes_rec[str(i)] = timed_resync(net, i, sb["hash"], a.sync_timeout, dry_run_height=h0 if first else None, force_peers=half_b[:2])
            nodes_rec[str(i)]["heal_to_tip_s"] = round(time.monotonic() - t_heal, 1)
            nodes_rec[str(i)]["path"] = "RESYNC_FROM_SCRATCH (the node was not stuck, so --repair-agc-state refuses)"
            first = False
            say(f"  node {i}: resync from scratch, {nodes_rec[str(i)]['total_s']} s from stop to the winning tip (reached: {nodes_rec[str(i)]['reached_tip']})")
            if not nodes_rec[str(i)]["reached_tip"]:
                raise Fail(f"node {i} did not reach the winning tip within {a.sync_timeout:.0f} s of its restart")
    rec["recovery"] = nodes_rec
    if a.resync_node is not None:
        rec["resync_from_scratch_on_a_healthy_node"] = timed_resync(net, a.resync_node, sb["hash"], a.sync_timeout)
    agree = lv.agreement_at_every_height(net)
    rec["agreement_after_recovery"] = agree
    for i in range(net.n):
        kept = lv.still_in_chain(losing_rows, lambda h, i=i: lv.hash_at(net, i, h))
        if kept:
            raise Fail(f"blocks of the losing side are still in node {i}'s chain after the recovery: {kept[:3]}")
    lv.require_healthy(net)
    say(f"  all {net.n} nodes are on the winning tip {sb['hash'][:10]}; {agree['headers_compared']} hashes compared, all equal")


def recover_node(net: A.Net, i: int, want_tip: str, losing: list[str], own_tip: str, t_heal: float, a, chosen: list[int]) -> dict:
    """One stuck node, by the text the node prints: stop, `--repair-agc-state H` (a dry run, saved), `--confirm-repair H` (the same H), start, wait for the tip.
    `chosen`: the peers on the wanted chain the operator names, as both texts say."""
    out: dict = {}
    log = log_since(net, i, 0)
    h = repair_height(log)
    if h is None:
        below = below_floor_named(log)
        if below is None:
            raise Fail(f"node {i}: its log has neither `TO RESYNC: ... --repair-agc-state N` nor a from-scratch line naming a fork below its floor; the text the "
                       f"operator follows is missing (resync named: {resync_from_scratch_named(log)})")
        # the node named the from-scratch procedure for a fork below its rewind floor (`resync_instruction`): the operator follows THAT text, literally. DW-2362: it
        # must tell them to name peers on the chain they want, or the wiped node goes back to its old companions, whose standing it keeps, and to the losing chain
        if not from_scratch_names_peers(log):
            raise Fail(f"node {i}: the from-scratch text it printed does not tell the operator to name peers with `force_sync_peers`")
        out = timed_resync(net, i, want_tip, a.sync_timeout, force_peers=chosen)
        out["normal_restart"] = back_to_normal(net, i, want_tip, a.sync_timeout)
        out.update({"path": "RESYNC_FROM_SCRATCH (the stuck node named it: its fork is below its rewind floor)", "fork_named": below[0], "floor_named": below[1],
                    "repair_height": None, "log_line": log_lines(log, r"BELOW WHAT THIS NODE CAN REWIND TO", 1),
                    "operator_total_s": out.get("total_s"), "heal_to_tip_s": round(time.monotonic() - t_heal, 1)})
        if not out["reached_tip"]:
            raise Fail(f"node {i} did not reach the winning tip within {a.sync_timeout:.0f} s of its restart (from scratch, as it named)")
        return out
    if not repair_names_peers(log):
        raise Fail(f"node {i}: the repair text it printed does not tell the operator to name peers with `force_sync_peers`")
    out["repair_height"] = h
    out["log_line"] = log_lines(log, r"TO RESYNC", 1)
    t_op = time.monotonic()
    out["stop"] = stop_node(net, i)
    node_bin = str(L().BIN / "agc_node")
    base = [node_bin, "-b", str(node_dir(net, i)), "--network", "localnet", "--disable-splash-screen"]
    t = time.monotonic()
    rc, so, se = run_tool(base + ["--repair-agc-state", str(h)], timeout=600)
    out["dry_run"] = {"seconds": round(time.monotonic() - t, 1), "exit": rc, "text": (so + se)[-6000:]}
    if rc != 0:
        raise Fail(f"node {i}: the dry run exited {rc}: {(so + se)[-400:]}")
    out["dry_run"]["losing_blocks"] = losing_blocks_listed(so + se, losing, own_tip)
    t = time.monotonic()
    rc, so, se = run_tool(base + ["--repair-agc-state", str(h), "--confirm-repair", str(h)], timeout=900)
    out["confirm"] = {"seconds": round(time.monotonic() - t, 1), "exit": rc, "text": (so + se)[-1500:]}
    if rc != 0:
        raise Fail(f"node {i}: --confirm-repair {h} exited {rc}: {(so + se)[-400:]}")
    t = time.monotonic()
    start_with_args(net, i, force_sync_arg(net, chosen))
    out["force_sync_peers"] = chosen
    out["first_answer_s"] = wait_first_answer(net, i)
    tip_s = wait_node_tip(net, i, want_tip, a.sync_timeout)
    out["restart_to_tip_s"] = round(time.monotonic() - t, 1) if tip_s is not None else None
    out["operator_total_s"] = round(time.monotonic() - t_op, 1)
    out["heal_to_tip_s"] = round(time.monotonic() - t_heal, 1)
    if tip_s is None:
        raise Fail(f"node {i} did not reach the winning tip within {a.sync_timeout:.0f} s of its restart")
    out["reached_tip"] = True
    out["normal_restart"] = back_to_normal(net, i, want_tip, a.sync_timeout)
    return out


def force_sync_arg(net: A.Net, peers: list[int]) -> list[str]:
    """`-p base_node.force_sync_peers=["<pk>::/ip4/127.0.0.1/tcp/<port>", ...]`: the node syncs from ONLY these peers (Story 12.3, DW-322)."""
    seeds = ", ".join(f'"{net.pk(j)}::/ip4/127.0.0.1/tcp/{net.nodes[j]["p2p"]}"' for j in peers)
    return ["-p", f"base_node.force_sync_peers=[{seeds}]"]


def pinned_arg(net: A.Net, peers: list[int]) -> list[str]:
    """`-p base_node.pinned_peers=["<pk>::/ip4/127.0.0.1/tcp/<port>", ...]`: the node always dials and keeps these peers, never trims or bans them (Story 20.16)."""
    seeds = ", ".join(f'"{net.pk(j)}::/ip4/127.0.0.1/tcp/{net.nodes[j]["p2p"]}"' for j in peers)
    return ["-p", f"base_node.pinned_peers=[{seeds}]"]


def back_to_normal(net: A.Net, i: int, want_tip: str, timeout: float) -> dict:
    """A node resynced from named peers, restarted on its own arguments: it must still be on the wanted chain when it chooses its peers itself."""
    rec = {"stop": stop_node(net, i)}
    A.start_node(net, i)
    rec["first_answer_s"] = wait_first_answer(net, i, 300)
    rec["to_tip_s"] = wait_node_tip(net, i, want_tip, timeout)
    if rec["to_tip_s"] is None:
        raise Fail(f"node {i}, resynced from named peers, was not on the winning tip after a restart on its own arguments")
    return rec


def timed_resync(net: A.Net, i: int, want_tip: str, timeout: float, dry_run_height: int | None = None, force_peers: list[int] | None = None) -> dict:
    """RESYNC_FROM_SCRATCH on node i: stop, (optionally the documented dry run first, to record what it says), delete agc_state and agc_blocks, start, wait for
    the tip. Reports the wall time of each phase."""
    t_all = time.monotonic()
    rec = {"stop": stop_node(net, i)}
    if dry_run_height is not None:
        t = time.monotonic()
        rc, so, se = run_tool([str(L().BIN / "agc_node"), "-b", str(node_dir(net, i)), "--network", "localnet", "--disable-splash-screen",
                               "--repair-agc-state", str(dry_run_height)], timeout=600)
        rec["documented_dry_run"] = {"height": dry_run_height, "seconds": round(time.monotonic() - t, 1), "exit": rc, "text": (so + se).strip()[-1500:]}
    t = time.monotonic()
    rec["deleted"] = wipe_state(net, i)
    rec["delete_s"] = round(time.monotonic() - t, 2)
    t = time.monotonic()
    if force_peers:
        start_with_args(net, i, force_sync_arg(net, force_peers))
        rec["force_sync_peers"] = force_peers
    else:
        A.start_node(net, i)
    rec["first_answer_s"] = wait_first_answer(net, i, 300)
    s = wait_node_tip(net, i, want_tip, timeout)
    rec["restart_to_tip_s"] = round(time.monotonic() - t, 1) if s is not None else None
    rec["total_s"] = round(time.monotonic() - t_all, 1)
    rec["reached_tip"] = s is not None
    return rec


# ---------------------------------------------------------------------------------------------------------------
# T1 (c): the checkpoint door
# ---------------------------------------------------------------------------------------------------------------
def cmd_checkpoint_door(a, net: A.Net, res: dict) -> None:
    lv = L()
    if net.n < 4:
        raise Fail("checkpoint-door needs the ten-node network (at least 4 nodes)")
    lv.require_epoch_constants()
    parity, max_pending = LV.need(lv.K, "WORK_PARITY_PERCENT", "MAX_PENDING_CHECKPOINTS")
    epoch = lv.EPOCH_LEN
    expected = equivocation_expected(a.x_blocks, a.y_blocks, parity)
    res.update({"scope": SCOPE_SENTENCE, "work_parity_percent": parity, "max_pending": max_pending, "epoch_blocks": epoch, "expected_equivocation": expected})
    half_a, half_b = net.half("a"), net.half("b")
    ma, mb = half_a[0], half_b[0]
    state = {"banned": False}
    lv.require_healthy(net)
    base = lv.require_single_tip(net, "before the checkpoint leg", timeout=60)
    if base["height"] < 12:
        rows = lv.mine(net, ma, 12 - base["height"])
        base = lv.require_single_tip(net, "after the warm-up blocks", timeout=60, want=rows[-1]["hash"])
    try:
        # 1. a signed checkpoint on the common chain, to all ten
        hc = base["height"] - 2
        hash_c = lv.hash_at(net, 0, hc)
        wire_c = sign_checkpoint(hc, hash_c)
        first = submit_all(net, wire_c, list(range(net.n)))
        second = submit_all(net, wire_c, list(range(net.n)))
        res["common"] = {"height": hc, "hash": hash_c, "first": first, "second": second}
        if any(r["state"] != "ACCEPTED" or r["persisted"] is not True for r in first.values()):
            raise Fail(f"a signed checkpoint on the common chain was not ACCEPTED with persisted true on every node: {words(first)}")
        if any(r["state"] != "ALREADY_HELD" for r in second.values()):
            raise Fail(f"the second submission was not ALREADY_HELD everywhere: {words(second)}")
        say(f"checkpoint at height {hc}: ACCEPTED, persisted on all {net.n}; a second submission: ALREADY_HELD on all")

        # 2. equivocation over a short partition
        h0 = base["height"]
        state["banned"] = True
        ban_between(net, half_a, half_b)
        res["partition_established_s"] = wait_no_cross(net, half_a, half_b)
        for i in half_a:        # a node whose only peers were across the cut must find its own half again (seen: node 9 offline for a minute)
            if i != ma:
                dial(net, i, [ma])
        for i in half_b:
            if i != mb:
                dial(net, i, [mb])
        out: dict = {}
        errs: list[str] = []

        def side(name, node, blocks):
            try:
                out[name] = lv.mine(net, node, blocks, pause_ms=100)
            except Exception as e:  # noqa: BLE001
                errs.append(f"{name}: {e}")
        ths = [threading.Thread(target=side, args=("x", ma, a.x_blocks)), threading.Thread(target=side, args=("y", mb, a.y_blocks))]
        [t.start() for t in ths]
        [t.join() for t in ths]
        if errs:
            raise Fail("; ".join(errs))
        sx = lv.require_single_tip(net, "half A", half_a, timeout=240)
        sy = lv.require_single_tip(net, "half B", half_b, timeout=240)
        eq_h = h0 + a.x_blocks
        hash_x = out["x"][-1]["hash"]
        hash_y = lv.hash_at(net, mb, eq_h)
        if hash_x == hash_y or sx["height"] != eq_h:
            raise Fail(f"the halves did not diverge at height {eq_h}: X {hash_x[:10]} Y {hash_y[:10]}")
        wire_x, wire_y = sign_checkpoint(eq_h, hash_x), sign_checkpoint(eq_h, hash_y)
        # before the heal: each half is offered both; the founder key has signed two blocks at one height
        before_x = submit_all(net, wire_x, list(range(net.n)))
        before_y = submit_all(net, wire_y, list(range(net.n)))
        res["equivocation"] = {"height": eq_h, "x_hash": hash_x, "y_hash": hash_y, "x_tip": sx, "y_tip": sy,
                               "before_heal": {"x": before_x, "y": before_y}}
        if any(before_x[i]["state"] != "ACCEPTED" for i in half_a) or any(before_y[i]["state"] != "ACCEPTED" for i in half_b):
            raise Fail(f"each half should accept its own block's checkpoint: X {words(before_x)} Y {words(before_y)}")
        say(f"equivocation at height {eq_h}: each half ACCEPTED its own; the other half's answer: X on B nodes {sorted(set(before_x[i]['state'] for i in half_b))}, "
            f"Y on A nodes {sorted(set(before_y[i]['state'] for i in half_a))}")
        # heal
        t_heal = time.monotonic()
        A.lift_bans(net)
        state["banned"] = False
        if expected["x_branch_honoured"]:
            time.sleep(a.settle_honoured)
            tips = lv.agc_tips(net)
            res["equivocation"]["after_heal_honoured"] = {str(i): (v or {}).get("hash") for i, v in tips.items()}
            kept_x = [i for i in half_a if (tips[i] or {}).get("hash") == hash_x or (tips[i] or {}).get("hash") == sx["hash"]]
            res["equivocation"]["a_nodes_kept_x"] = kept_x
            if sorted(kept_x) != sorted(half_a):
                raise Fail(f"the X branch is at or above the work-parity share, so the A nodes should keep it: {kept_x} did; tips {lv.fmt(tips)}")
            say(f"X's branch is at or above the parity share: A-side nodes stayed on X after the heal ({lv.fmt(tips)}): the split D-231 section 4 accepts")
            res["ended_split"] = ("the network is left split on purpose: the A nodes hold X's checkpoint and refuse the heavier Y chain (the documented outcome for a stolen "
                                  "key, D-231 section 4); recovery is the operator's, and a checkpoint cannot re-point a node, so this run ends here")
            res["health_after_heal"] = {str(i): (v or {}).get("health") for i, v in tips.items()}
            return
        else:
            ok, t, _ = lv.wait_single_tip(net, timeout=a.heal_timeout, want=sy["hash"], stable=1.0)
            if not ok:
                A.lift_bans(net)
                for i in half_a[:2]:
                    dial(net, i, half_b[:2])
                ok, t, _ = lv.wait_single_tip(net, timeout=a.heal_timeout, want=sy["hash"], stable=1.0)
            if not ok:
                raise Fail(f"no convergence on Y's chain after the heal: {lv.fmt(t)}")
            res["equivocation"]["heal_to_convergence_s"] = round(time.monotonic() - t_heal, 1)
            after_y = submit_all(net, wire_y, list(range(net.n)))
            after_x = submit_all(net, wire_x, list(range(net.n)))
            after_c = submit_all(net, wire_c, list(range(net.n)))
            res["equivocation"]["after_heal"] = {"y": after_y, "x": after_x, "common": after_c}
            if any(r["state"] not in ("ACCEPTED", "ALREADY_HELD") for r in after_y.values()):
                raise Fail(f"Y's checkpoint is not held on every node after the heal: {words(after_y)}")
            if any(r["state"] != "REFUSED" for r in after_x.values()):
                raise Fail(f"X's checkpoint should be refused everywhere after the heal: {words(after_x)}")
            if any(r["state"] != "ALREADY_HELD" for r in after_c.values()):
                raise Fail(f"the common checkpoint should still be held everywhere: {words(after_c)}")
            again = submit_all(net, wire_y, list(range(net.n)))
            if any(r["state"] != "ALREADY_HELD" for r in again.values()):
                raise Fail(f"Y's checkpoint is not ALREADY_HELD on every node: {words(again)}")
            res["equivocation"]["y_held_everywhere"] = True
            say(f"healed onto Y's chain in {res['equivocation']['heal_to_convergence_s']} s; Y's checkpoint: {words(after_y)}; X's: all REFUSED; common: ALREADY_HELD")
            lv.agreement_at_every_height(net)

        # 3. SIGKILL restart of a node holding a checkpoint
        victim = half_a[1] if len(half_a) > 1 else half_a[0]
        if not expected["x_branch_honoured"]:
            pid = A.kill_node(net, victim)
            A.start_node(net, victim)
            first_answer = wait_first_answer(net, victim)
            s = wait_node_tip(net, victim, lv.agc_tip(net, mb)["hash"], 120)
            held_y = submit_checkpoint(net, victim, wire_y)
            held_c = submit_checkpoint(net, victim, wire_c)
            res["restart"] = {"node": victim, "killed_pid": pid, "first_answer_s": first_answer, "to_tip_s": s, "y": held_y, "common": held_c}
            if held_y["state"] != "ALREADY_HELD" or held_c["state"] != "ALREADY_HELD":
                raise Fail(f"after SIGKILL and restart node {victim} does not hold its checkpoints: Y {held_y['state']} common {held_c['state']}")
            say(f"node {victim} SIGKILLed and restarted: it holds Y's and the common checkpoint (ALREADY_HELD), re-verified from founder_checkpoints.dat")

        # 4. a junk flood, then a genuine pending checkpoint for a block not yet downloaded
        res["junk"] = junk_leg(a, net, lv, max_pending, epoch)
        lv.require_healthy(net)
        res["agreement_final"] = lv.agreement_at_every_height(net)
    finally:
        if state["banned"]:
            A.shield_cleanup()
            say("the run ended while the network was partitioned: lifting the bans")
            try:
                A.lift_bans(net)
            except Exception as e:  # noqa: BLE001
                say(f"WARNING: could not lift the bans ({e}); they expire in {A.BAN_SECONDS} s")


def junk_leg(a, net: A.Net, lv, max_pending: int, epoch: int) -> dict:
    victim = net.n - 1
    others = [i for i in range(net.n) if i != victim]
    rec: dict = {"victim": victim}
    isolated = False
    try:
        ban_between(net, [victim], others)
        isolated = True
        wait_no_cross(net, [victim], others)
        tip_v = lv.agc_tip(net, victim)["height"]
        rows = lv.mine(net, 0, 3)
        tip0 = lv.require_single_tip(net, "the rest after three blocks", others, timeout=60, want=rows[-1]["hash"])
        if lv.agc_tip(net, victim)["height"] != tip_v:
            raise Fail("the victim moved while it was isolated")
        future_h = tip_v + 3
        future_hash = lv.hash_at(net, 0, future_h)
        # eight junk (the published key, a signature that does not verify), each inside the window and for a block the victim has not downloaded
        junk = []
        for k in range(max_pending):
            h = tip_v + 1 + (k % epoch)
            wire = flip_signature(sign_checkpoint(h, secrets.token_hex(32)))
            junk.append(submit_checkpoint(net, victim, wire))
        far = [submit_checkpoint(net, victim, flip_signature(sign_checkpoint(tip_v + epoch + 1 + k, secrets.token_hex(32)))) for k in range(3)]
        genuine = sign_checkpoint(future_h, future_hash)
        g1 = submit_checkpoint(net, victim, genuine)
        rec.update({"tip_before": tip_v, "future_height": future_h, "future_hash": future_hash, "junk_in_window": junk, "junk_past_one_epoch": far, "genuine_for_an_undownloaded_block": g1})
        if any(r["state"] != "REFUSED" for r in junk + far):
            raise Fail(f"junk checkpoints were not all refused: {words({k: r for k, r in enumerate(junk + far)})}")
        if g1["state"] != "PENDING":
            raise Fail(f"the genuine checkpoint after {max_pending} junk ones is {g1['state']} ({g1['raw']}), not PENDING")
        say(f"{max_pending} junk checkpoints refused on admission, {len(far)} past one epoch refused, then the genuine one for undownloaded block {future_h}: PENDING")
        A.lift_bans(net)
        isolated = False
        dial(net, victim, [0, 1])
        s = wait_node_tip(net, victim, tip0["hash"], 120)
        g2 = submit_checkpoint(net, victim, genuine)
        rec.update({"victim_reached_tip_s": s, "genuine_after_the_block_arrived": g2})
        if s is None or g2["state"] != "ALREADY_HELD":
            raise Fail(f"after the victim downloaded the block the genuine checkpoint should be held (ALREADY_HELD): tip reached {s}, answer {g2['state']}")
        say("the victim downloaded the block: the pending checkpoint was verified once and HELD (ALREADY_HELD)")
    finally:
        if isolated:
            A.shield_cleanup()
            A.lift_bans(net)
    return rec


# ---------------------------------------------------------------------------------------------------------------
# T3: the eclipse
# ---------------------------------------------------------------------------------------------------------------
def cmd_eclipse(a, net: A.Net, res: dict) -> None:
    lv = L()
    roles = eclipse_roles(net.n)
    v, h, hostile = roles["victim"], roles["honest"], roles["hostile"]
    consts = lv.require_node_constants()
    res.update({"scope": SCOPE_SENTENCE, "roles": roles, "max_rewind_depth": consts["MAX_REWIND_DEPTH"],
                "untested_liar": ("a peer that LIES about its claimed work needs a patched binary and is not built here; the unit test "
                                  "`an_inbound_liar_claiming_u128_max_never_holds_the_gate_while_an_outbound_peer_claims_more_than_us` (agc_peer_sync.rs) is the evidence")})
    legs = [x.strip() for x in a.legs.split(",") if x.strip()]
    frozen: list[int] = []
    try:
        lv.require_healthy(net)
        base = lv.require_single_tip(net, "before the eclipse", timeout=60)
        res["fork_point"] = {"height": base["height"], "hash": base["hash"]}
        # the honest peer is cut off from everyone: the hostile nodes mine a lighter branch among themselves and the victim follows them
        others = [i for i in range(net.n) if i != h]
        ban_between(net, [h], others)
        wait_no_cross(net, [h], others)
        lighter = a.hostile_blocks
        heavier = a.honest_blocks
        xs = lv.mine(net, hostile[0], lighter, pause_ms=50)
        lv.require_single_tip(net, "hostile nodes and the victim", hostile + [v], timeout=120, want=xs[-1]["hash"])
        hs = lv.mine(net, h, heavier, pause_ms=50)
        honest_tip = lv.agc_tip(net, h)
        hostile_tip = lv.agc_tip(net, hostile[0])
        res["branches"] = {"hostile": {"blocks": lighter, "tip": hostile_tip}, "honest": {"blocks": heavier, "tip": honest_tip}}
        if hs[-1]["hash"] != honest_tip["hash"] or honest_tip["height"] <= hostile_tip["height"]:
            raise Fail(f"the honest branch is not the heavier one: honest {honest_tip} hostile {hostile_tip}")
        if len(legs) != 1:
            # a leg leaves the victim on the honest chain and its live hostile peers pull that chain from it (a correct node follows the heavier chain), so
            # a second leg would find no hostile branch left: one leg a run, each on a fresh network (`up.sh --nodes 11`)
            raise Fail(f"run ONE eclipse leg per fresh network (got {legs}): the first leg ends the hostile branch")
        for leg in legs:
            if leg in ("a1", "a2", "a3", "a4"):
                k = {"a1": 3, "a2": len(hostile), "a3": 3, "a4": 3}[leg]
                res[leg] = victim_syncs(a, net, lv, leg, v, h, hostile, k, honest_tip, hostile_tip, frozen, force_sync=(leg == "a3"), pinned=(leg == "a4"))
            elif leg == "b":
                res["b"] = from_genesis_case(a, net, lv, v, h, hostile, consts, frozen)
            else:
                raise Fail(f"unknown eclipse leg {leg!r} (a1, a2, a3, a4, b)")
    finally:
        A.shield_cleanup()
        for i in frozen:
            try:
                thaw_node(net, i)
            except Exception as e:  # noqa: BLE001
                say(f"WARNING: could not thaw node {i}: {e}")
        try:
            A.lift_bans(net)
        except Exception as e:  # noqa: BLE001
            say(f"WARNING: could not lift the bans ({e}); they expire in {A.BAN_SECONDS} s")


def bring_victim_to_hostile_chain(net, lv, v, h, hostile, hostile_tip, extra_args=None, wipe=True) -> dict:
    """The victim, cut off from the honest peer, is wiped and syncs the hostile branch from the hostile nodes alone."""
    rec: dict = {}
    # the victim must not reach the honest peer while it is rebuilt: ban both ways BEFORE the stop (the ban lives in the peer db, which a wipe of agc_state keeps)
    ban_between(net, [v], [h])
    wait_no_cross(net, [v], [h], timeout=120)
    rec["stop"] = stop_node(net, v)
    if wipe:
        wipe_state(net, v)
    start_with_args(net, v, extra_args or [])
    rec["first_answer_s"] = wait_first_answer(net, v, 300)
    time.sleep(3)
    wait_no_cross(net, [v], [h], timeout=120)
    s = wait_node_tip(net, v, hostile_tip["hash"], 600)
    rec["to_hostile_tip_s"] = s
    if s is None:
        raise Fail(f"the victim did not reach the hostile branch's tip {hostile_tip['height']} from the hostile nodes alone")
    return rec


def victim_syncs(a, net, lv, leg, v, h, hostile, k, honest_tip, hostile_tip, frozen, force_sync: bool, pinned: bool = False) -> dict:
    say(f"eclipse {leg}: the victim (node {v}) is on the hostile branch, {k} of {len(hostile)} hostile nodes are frozen, then the honest peer (node {h}) is let in")
    rec = bring_victim_to_hostile_chain(net, lv, v, h, hostile, hostile_tip)
    rec["force_sync_peers"] = force_sync
    rec["pinned_peers"] = pinned
    if pinned:
        # Story 20.16: the operator PINS the honest peer (always dialled, never trimmed, never banned) and keeps every other setting: the victim still follows
        # whoever is heaviest, but the honest peer is among the peers it always has
        rec["restart_with_pinned_peers"] = {"stop": stop_node(net, v)}
        start_with_args(net, v, pinned_arg(net, [h]))
        rec["restart_with_pinned_peers"]["first_answer_s"] = wait_first_answer(net, v, 300)
        again = lv.agc_tip(net, v)
        if not again or again["hash"] != hostile_tip["hash"]:
            raise Fail(f"the victim should come back on the hostile branch: {again}")
    if force_sync:
        # the operator names the honest peer as the ONLY peer the victim syncs from (`force_sync_peers`, Story 12.3): restart the victim on its hostile-branch state
        rec["restart_with_force_sync_peers"] = {"stop": stop_node(net, v)}
        start_with_args(net, v, force_sync_arg(net, [h]))
        rec["restart_with_force_sync_peers"]["first_answer_s"] = wait_first_answer(net, v, 300)
        again = lv.agc_tip(net, v)
        if not again or again["hash"] != hostile_tip["hash"]:
            raise Fail(f"the victim should come back on the hostile branch: {again}")
    log0 = log_size(net, v)
    plan = freeze_plan(hostile, k)
    for i in plan:
        freeze_node(net, i)
        frozen.append(i)
    rec["frozen"] = plan
    # the victim connects to the honest peer: lift the bans on those two nodes alone (the honest peer stays cut from the hostile ones, who ban it)
    unban_all(net, [v, h])
    t0 = time.monotonic()
    dial(net, v, [h])
    s = wait_node_tip(net, v, honest_tip["hash"], a.sync_timeout)
    rec["reached_honest_tip"] = s is not None
    rec["seconds_to_honest_tip"] = round(time.monotonic() - t0, 1) if s is not None else None
    rec["honest_dependence"] = honest_dependence(s is not None)
    text = log_since(net, v, log0)
    rec["victim_log"] = {"bans_and_faults": log_lines(text, r"\b(ban|banned|fault|misbehav)", ignore_case=True), "stuck": log_lines(text, r"stuck|MAX_REWIND_DEPTH", ignore_case=True),
                         "slow_polls": log_lines(text, r"timed out|slow|no verified progress", ignore_case=True)}
    rec["victim_tip_at_end"] = lv.agc_tip(net, v)
    for i in plan:
        thaw_node(net, i)
        frozen.remove(i)
    say(f"  {leg}: {rec['honest_dependence']}; {'reached the honest tip in ' + str(rec['seconds_to_honest_tip']) + ' s' if s is not None else 'did not reach it within ' + str(a.sync_timeout) + ' s'}")
    # put the cut back: the victim is on the honest chain now, the honest peer is again cut from everyone for the next leg (the hostile nodes' own bans
    # on it were never lifted, so there is no window in which the heavier chain can reach them)
    others = [i for i in range(net.n) if i != h]
    ban_between(net, [h], others)
    wait_no_cross(net, [h], others)
    return rec


def from_genesis_case(a, net, lv, v, h, hostile, consts, frozen) -> dict:
    """DW-632's case: a victim fed only by hostile peers past the rewind cap, then shown the honest heavier chain. Stuck, and recovered only by the resync procedure."""
    rec: dict = {}
    cap = consts["MAX_REWIND_DEPTH"]
    cur_h = lv.agc_tip(net, hostile[0])["height"]
    cur_honest = lv.agc_tip(net, h)["height"]
    need_hostile = cap + a.b_margin
    more_h = max(0, need_hostile - cur_h)
    xs = lv.mine(net, hostile[0], more_h, pause_ms=50) if more_h else []
    hostile_tip = lv.agc_tip(net, hostile[0])
    lv.require_single_tip(net, "the hostile nodes", hostile, timeout=300, want=hostile_tip["hash"])
    more_honest = max(0, hostile_tip["height"] + PAST_CAP_MARGIN - cur_honest)
    if more_honest:
        lv.mine(net, h, more_honest, pause_ms=50)
    honest_tip = lv.agc_tip(net, h)
    if honest_tip["height"] <= hostile_tip["height"]:
        raise Fail("the honest chain must be the heavier one")
    rec["branches"] = {"hostile": hostile_tip, "honest": honest_tip, "rewind_cap": cap}
    say(f"eclipse b: hostile branch {hostile_tip['height']} blocks, honest {honest_tip['height']}; the rewind cap is {cap}")
    rec["bootstrap"] = bring_victim_to_hostile_chain(net, lv, v, h, hostile, hostile_tip)
    log0 = log_size(net, v)
    unban_all(net, [v, h])
    t0 = time.monotonic()
    dial(net, v, [h])
    stuck = None
    said = {"log_warning_after_s": r"parts from ours deeper|THIS NODE CANNOT FOLLOW THE HEAVIEST CHAIN", "alert_after_s": r"AGC_ALERT raise (other_history|cannot_follow)"}
    rec.update({k: None for k in said})
    deadline = time.monotonic() + a.stuck_timeout
    while time.monotonic() < deadline:
        t = lv.agc_tip(net, v)
        if any(rec[k] is None for k in said):
            so_far = log_since(net, v, log0)
            for k, pattern in said.items():
                if rec[k] is None and log_lines(so_far, pattern, 1):
                    rec[k] = round(time.monotonic() - t0, 1)
        if t and t["health"].startswith(STUCK_PREFIX):
            stuck = {"seconds": round(time.monotonic() - t0, 1), "health": t["health"], "tip": t["hash"], "height": t["height"]}
            break
        time.sleep(1)
    at_end = lv.agc_tip(net, v)
    text = log_since(net, v, log0)
    rec["alert_text"] = log_lines(text, r"AGC_ALERT", 10)
    rec["observed_s"] = round(time.monotonic() - t0, 1)
    rec["stuck"] = stuck
    rec["health_at_end"] = (at_end or {}).get("health")
    rec["victim_tip_at_end"] = at_end
    rec["peer_sync_warnings"] = len(log_lines(text, r"parts from ours deeper", 10_000))
    rec["engine_cannot_follow_line"] = len(log_lines(text, r"THIS NODE CANNOT FOLLOW THE HEAVIEST CHAIN", 10_000))
    rec["engine_text"] = log_lines(text, r"TO RESYNC|BELOW WHAT THIS NODE CAN REWIND", 4)
    rec["resync_from_scratch_named"] = resync_from_scratch_named(text)
    rec["repair_height_named"] = repair_height(text)
    if not at_end or at_end["hash"] != hostile_tip["hash"]:
        raise Fail(f"the victim must stay on the hostile branch while it is shown the heavier one: {at_end}")
    say(f"  b: after {rec['observed_s']} s the victim is still on the hostile branch ({at_end['height']}), health {at_end['health']!r}; stuck reported: {stuck is not None}; "
        f"peer-sync warnings {rec['peer_sync_warnings']}, engine 'cannot follow' lines {rec['engine_cannot_follow_line']}")
    # the documented repair command: shown on the stopped victim (it refuses when the node is not stuck), then the from-scratch procedure
    rec["recovery"] = timed_resync(net, v, honest_tip["hash"], a.sync_timeout, dry_run_height=rec["repair_height_named"] if rec["repair_height_named"] is not None else 0, force_peers=[h])
    rec["honest_dependence"] = honest_dependence(rec["recovery"]["reached_tip"])
    say(f"  b: resync from scratch: {rec['recovery']['total_s']} s from stop to the honest tip")
    return rec


# ---------------------------------------------------------------------------------------------------------------
# Story 18.11 (R11): the hostile peer's scripts (Story 18.10's `agc_hostile_peer` example) as ten-node legs
# ---------------------------------------------------------------------------------------------------------------
HOSTILE_SCRIPTS = ("session-fill", "stream-pin")
# The honest peer's `get_agc_tip` median while the attack is open must stay within this factor of the SAME run's baseline median (H0, taken just before and
# just after, on the same network). Why 3: a pinned or refused honest peer shows as the tool's 10 s timeout floor (about 100 x an 83 ms baseline, Story 18.10),
# so 3 x separates a real denial from load noise (Story 18.10 saw one 5-timeout trial that was noise, which the worst-of-two baselines absorbs).
HOSTILE_SLOWDOWN_FACTOR = 3.0
HOSTILE_RESULT_KEYS = {"session-fill": ("honest_peer",), "stream-pin": ("honest_peer_stream_open", "honest_peer_tip")}


def parse_tool_json(stdout: str) -> dict:
    """The tool prints ONE JSON line on stdout (its own logs go to stderr); the LAST non-empty line is read."""
    lines = [ln for ln in stdout.splitlines() if ln.strip()]
    if not lines:
        raise Fail("the hostile-peer tool printed nothing on stdout")
    try:
        return json.loads(lines[-1])
    except ValueError as e:
        raise Fail(f"the hostile-peer tool's last stdout line is not JSON: {lines[-1][:200]!r} ({e})") from e


def _median(block: dict | None) -> float | None:
    m = (block or {}).get("median_ms")
    return float(m) if isinstance(m, (int, float)) else None


def hostile_leg_verdict(script: str, baseline_before: dict, baseline_after: dict, attack: dict, chosen: dict | None = None, factor: float = HOSTILE_SLOWDOWN_FACTOR) -> dict:
    """Red or green for one hostile-peer leg, from the tool's own numbers and the network's, nothing typed. `baseline_*` are H0's JSON (`honest_peer` block), `attack`
    the script's JSON, `chosen` what the leg measured on the honest nodes WHILE the attack was open: {"reached": bool, "seconds": float|None, "bound_s": float}.

    session-fill (EA-3, Story 18.7): the tool's own honest peer DIALS IN, so it is an inbound stranger, and Story 18.7 refuses strangers once the general share is
    full ("the price of the split", its results). That refusal is recorded as `stranger_refused` and is NOT a red. What 18.7 promises is that the peers THIS NODE
    CHOSE (it dialled them) are served from the reserve: the honest nodes of the network must still reach the tip mined while the pool is full, within the bound.
    stream-pin (DW-947, Story 18.8): the tool's honest stream-open probe must open and deliver its first item, and its `get_agc_tip` calls must all succeed with a
    median within `factor` x the larger control median; the chosen-peer reading is required here too.
    Both need the control healthy (0 failures, a median) before and after."""
    if script not in HOSTILE_SCRIPTS:
        raise Fail(f"unknown hostile-peer script {script!r} (one of {', '.join(HOSTILE_SCRIPTS)})")
    reds: list[str] = []
    base_meds = []
    for name, b in (("before", baseline_before), ("after", baseline_after)):
        hp = (b or {}).get("honest_peer") or {}
        m = _median(hp)
        if m is None or hp.get("failures", 1) != 0:
            reds.append(f"the control ({name}) is not healthy: {hp}")
        else:
            base_meds.append(m)
    bound = max(base_meds) * factor if base_meds else None
    out: dict = {"script": script, "control_medians_ms": base_meds, "bound_ms": bound, "factor": factor,
                 "attacker_sessions": attack.get("sessions_opened", attack.get("streams_opened"))}
    if not chosen or "reached" not in chosen:
        reds.append("the chosen-peer reading (do the honest nodes still reach a new tip while the attack is open) was not taken")
    elif not chosen["reached"]:
        reds.append(f"the victim did not reach the tip an honest node mined within {chosen.get('bound_s')} s while the attack was open")
    out["chosen_peer"] = chosen
    if script == "session-fill":
        # Story 18.7's bound, read from the node's own config by the tool: the hostile ids can hold at most pool_size - reserved_sessions places, whatever they
        # do, because the reserve is for peers the node chose. More held than that is the pre-fix pool (reservation 0: 91 held in the emulation of 2026-11-22).
        pool, reserve, held = attack.get("pool_size"), attack.get("reserved_sessions"), attack.get("sessions_opened")
        out["pool_size"], out["reserved_sessions"], out["hostile_sessions_held"] = pool, reserve, held
        if not all(isinstance(x, int) for x in (pool, reserve, held)):
            reds.append(f"the tool did not report pool_size, reserved_sessions and sessions_opened ({pool}, {reserve}, {held})")
        elif reserve <= 0:
            reds.append(f"the node's reserved share is {reserve}: no room is kept for the peers it chose")
        elif held > pool - reserve:
            reds.append(f"the hostile ids hold {held} sessions, more than pool {pool} - reserved {reserve} = {pool - reserve}: the reserve for chosen peers is not kept")
        stranger = attack.get("honest_peer") or {}
        out["stranger_refused"] = bool(stranger.get("connect_error")) or stranger.get("failures", 0) > 0
        out["stranger"] = stranger
        out["honest_median_ms"] = _median(stranger)
    else:
        tip = attack.get("honest_peer_tip") or {}
        if tip.get("failures", 1) != 0:
            reds.append(f"the honest peer had {tip.get('failures')} failed call(s) of {tip.get('samples')}: {tip.get('last_error') or tip.get('note')}")
        med = _median(tip)
        out["honest_median_ms"] = med
        if med is not None and bound is not None and med > bound:
            reds.append(f"the honest peer's median {med:.1f} ms is over {factor:g} x the control ({bound:.1f} ms)")
        so = attack.get("honest_peer_stream_open") or {}
        # Story 18.8 stops one address (and the idle limit stops any id) from holding a stream place forever; on loopback the per-address cap is EXEMPT (Story 18.7's
        # rule), so 16 hostile ids can hold every place until the idle limit, and a stranger asked at once may wait. That wait is recorded (`stranger_served_while_pinned`),
        # and what must hold is the late probe: after STREAM_IDLE_LIMIT + a margin, with the streams still held and unread, a fresh honest peer is served. CAVEAT (Vikram,
        # V18.11-1, DW-1144): the serving bucket's window is also 60 s, so this goes green when the bucket refills even if every place is still held; it shows recovery within
        # one serving window, not that the idle limit freed the places (the server's open-stream count is not read). Story 20.22a: the reading that DOES tell the two
        # apart is `stream_release_verdict` below (the node's own `AGC_SERVE_BUDGET_SPENT` line), run on real addresses by attack_matrix.py. This loopback tier leg is unchanged.
        out["stranger_served_while_pinned"] = bool(so.get("opened") and so.get("first_item_within_5s"))
        late = (attack.get("late") or {}).get("late_probe")
        out["late_probe"] = attack.get("late")
        if late is None:
            reds.append("the late probe (after the idle limit, the streams still held) was not taken")
        elif not (late.get("opened") and late.get("first_item_within_5s")):
            reds.append(f"after the idle limit ({(attack.get('late') or {}).get('stream_idle_limit_s')} s) a fresh honest peer is still not served a stream: {late}")
    out.update({"verdict": "red" if reds else "green", "reasons": reds})
    return out


# ---------------------------------------------------------------------------------------------------------------
# Story 20.22a (DW-1144): the stream leg tells the idle limit from the byte bucket's refill
# ---------------------------------------------------------------------------------------------------------------
# The legs of the attack matrix, in the order they run. attack_matrix.py's table must hold exactly these (unit-tested). A tier that is a command, not a CI job.
ATTACK_MATRIX_TIER = ("stream-pin", "stream-drip", "push-squat", "tip-flood", "junk-pieces", "header-replay", "gate-chain", "configured-peer", "pinned-peer",
                      # Story 20.22b: the connection legs
                      "listener-slow-one-address", "listener-slow-fleet", "listener-32", "listener-500", "identity-churn", "serve-drain")
# Story 19.17b (D-834, D-857 (d)): the difficulty legs with real hashing, a tier of their own beside the attack matrix (which keeps its 15 legs). One command runs them,
# `python3 testnet/scripts/pow_legs.py` (agc_live.py pow-legs); no CI job runs it. Their pure judges are in pow_legs.py (refusal_verdict, withheld_winner,
# reorg_record_verdict, spacing_for, stuck_verdict, stamp_pair_verdict, one_target_verdict, fold_samples, rise_cap_verdict, cap_bound_counts, stay_verdict,
# honest_control_verdict, stamps_half_verdict), tested by test_pow_legs.py.
POW_LEG_TIER = ("invalid-blocks", "withheld-branch", "past-cap-above-one", "stamp-pair", "rise-cap")
_SERVE_SPENT = re.compile(r"AGC_SERVE_BUDGET_SPENT: (?P<why>[^;]+); refusals so far (?P<refusals>\d+), bytes left (?P<bytes_left>\d+), streams open (?P<streams_open>\d+)")


def parse_serve_spent(text: str) -> list[dict]:
    """The node's own readings of its stream table: every `AGC_SERVE_BUDGET_SPENT` line (service.rs), which names why it refused, the bytes left and the streams open."""
    return [{"why": m["why"].strip(), "refusals": int(m["refusals"]), "bytes_left": int(m["bytes_left"]), "streams_open": int(m["streams_open"])}
            for m in _SERVE_SPENT.finditer(text)]


def stream_release_verdict(baseline_served: bool, server_lines: list[dict], probes: list[tuple[float, bool]], stranger_places: int, idle_limit_s: float,
                           release_by_s: float) -> dict:
    """PURE. Did the node free the stream places of hostile peers that never (or barely) read, and was it NOT the byte bucket? `probes` are (seconds after the
    hostile streams were opened, was a fresh stranger served a stream). `server_lines` is `parse_serve_spent` of the victim's log during the attack.

    invalid: no healthy baseline; the node never said its places were taken with bytes left; a line says the bytes were spent (then the refill confounds); no
    probe inside the idle limit, or one was served there (nothing was held); no probe after the idle limit.
    pass: refused inside the limit, served after it and no later than `release_by_s`. fail: not served by then."""
    invalid = []
    if not baseline_served:
        invalid.append("the honest probe was not served BEFORE the attack: it measures nothing")
    spent = [x for x in server_lines if x["why"] not in ("streams full", "no place left for this network")]      # both speak of places, not of bytes
    if spent:
        invalid.append(f"the node refused for another reason than the places ({spent[0]['why']}): the bucket's refill is not excluded")
    full = [x for x in server_lines if x["why"] == "streams full" and x["streams_open"] >= stranger_places and x["bytes_left"] > 0]
    if not full:
        invalid.append(f"the node never said it held {stranger_places} streams with bytes left: the places were not seen taken")
    inside = [ok for at, ok in probes if at < idle_limit_s]
    after = sorted((at, ok) for at, ok in probes if at > idle_limit_s)
    if not inside:
        invalid.append("no probe inside the idle limit")
    elif any(inside):
        invalid.append("a stranger was served INSIDE the idle limit: the places were not held, so there is nothing to release")
    if not after:
        invalid.append("no probe after the idle limit")
    out = {"server_reading": full[0] if full else None, "probes": [list(p) for p in probes], "idle_limit_s": idle_limit_s, "release_by_s": release_by_s}
    if invalid:
        return {**out, "verdict": "invalid", "reasons": invalid}
    served = next((at for at, ok in after if ok and at <= release_by_s), None)
    if served is None:
        return {**out, "verdict": "fail", "reasons": [f"a stranger was not served a stream by {release_by_s:g} s although the hostile peers read nothing useful: the places were not freed"]}
    return {**out, "verdict": "pass", "served_at_s": served,
            "reasons": [f"refused inside {idle_limit_s:g} s while the node said {full[0]['streams_open']} streams open and {full[0]['bytes_left']} bytes left; "
                        f"served at {served:g} s: no line says the bytes were spent (the node writes it at most once a minute), so freed places are the inference"]}


def hostile_tool_path() -> Path:
    return L().BIN / "examples" / "agc_hostile_peer"


def run_hostile_tool(net: A.Net, victim: int, sub: list[str], timeout: float, during=None):
    """Run the tool; return its JSON. With `during`, the tool is started with a hold, `during(json)` is called once the JSON is out and the hostile sessions are
    held, and the tool is stopped when it returns (its sessions die with it)."""
    tool_bin = hostile_tool_path()
    if not tool_bin.exists():
        raise Fail(f"{tool_bin} is missing: build it (cd node && cargo build --release --no-default-features -p agc_node --example agc_hostile_peer) at the same commit as the node")
    nd = net.nodes[victim]
    argv = [str(tool_bin), "--target-pubkey", nd["pk"], "--target-addr", f"/ip4/127.0.0.1/tcp/{nd['p2p']}", *sub]
    if sub[0] == "session-fill":
        # Story 20.8 (DW-1125): the tool fills to the TARGET's configured session limits, read from the victim's own config file.
        argv += ["--target-config", str(Path(nd["dir"]) / "localnet" / "config" / "config.toml")]
    say(f"  tool: {' '.join(sub)} -> node {victim}")
    if during is None:
        r = subprocess.run(argv + ([] if sub[0] == "baseline" else ["--hold-secs", "1"]), capture_output=True, text=True, timeout=timeout)
        if r.returncode != 0:
            raise Fail(f"agc_hostile_peer {' '.join(sub)} exited {r.returncode}: {r.stderr[-400:]}")
        return parse_tool_json(r.stdout)
    proc = subprocess.Popen(argv + ["--hold-secs", str(int(timeout))], stdout=subprocess.PIPE, stderr=subprocess.DEVNULL, text=True)
    try:
        line = proc.stdout.readline()
        if not line.strip():
            raise Fail(f"agc_hostile_peer {' '.join(sub)} printed no JSON (exit {proc.poll()})")
        js = parse_tool_json(line)
        during(js)
        if sub[0] == "stream-pin":
            line2 = proc.stdout.readline()          # the late probe: the tool waits STREAM_IDLE_LIMIT + 10 s, then prints it
            js["late"] = parse_tool_json(line2) if line2.strip() else None
        return js
    finally:
        proc.terminate()
        try:
            proc.wait(timeout=10)
        except subprocess.TimeoutExpired:
            proc.kill()


def record_mined(rows: list[dict]) -> None:
    """`end_leg` reads the last mined block from the MINED list of the module that RUNS the CLI. When agc_live.py is run as a script that module is `__main__`, a
    different object from the `agc_live` this file imports, so the blocks `mine()` recorded in the latter are not the ones L1 reads: copy them across."""
    main = sys.modules.get("__main__")
    mine_list = getattr(main, "MINED", None)
    if mine_list is None or mine_list is L().MINED:
        return
    for r in rows:
        mine_list.append((r["height"], r["hash"]))


def cmd_hostile_peer(a, net: A.Net, res: dict) -> None:
    """Ten nodes, one hostile identity set against node `--victim`. `--script all` (the default, what the tier runs) plays session-fill then stream-pin; each is H0 (the
    honest control), the script with its sessions HELD while an honest node mines and the victim must follow, H0 again. The caller's decorator runs the liveness checks."""
    lv = L()
    scripts = list(HOSTILE_SCRIPTS) if a.script == "all" else [a.script]
    for s in scripts:
        if s not in HOSTILE_SCRIPTS:
            raise Fail(f"unknown --script {s!r} (one of {', '.join(HOSTILE_SCRIPTS)}, or all)")
    victim = a.victim if a.victim is not None else net.n - 1
    miner = a.miner if a.miner != victim else 0
    lv.require_node_constants()
    l1_bound, l1_source = LV.l1_bound(lv.K)
    if l1_bound is None:
        raise Fail(f"no L1 bound is available ({l1_source}): the chosen-peer reading needs one")
    res.update({"scope": SCOPE_SENTENCE, "scripts": scripts, "victim": victim, "miner": miner, "samples": a.samples, "chosen_peer_bound_s": l1_bound, "chosen_peer_bound_source": l1_source,
                "not_run_here": {"H3": "Story 20.8: the scripts that serve run as their own three-node legs, testnet/scripts/hostile_serve.py"},
                "not_built": {"H4": "DW-1123 (a fresh RandomX key in a valid block)",
                              "H5": "DW-1124 (the 32 MiB coinbase-extra reservation)"}})
    lv.require_healthy(net)
    record_mined(lv.mine(net, miner, a.blocks, pause_ms=50))      # a chain with history: the stream script needs headers to stream
    lv.require_single_tip(net, "before the hostile peer", timeout=120)
    t = a.tool_timeout
    reds: list[str] = []
    for script in scripts:
        before = run_hostile_tool(net, victim, ["baseline", "--samples", str(a.samples)], t)
        chosen: dict = {}

        def while_open(js: dict, chosen=chosen) -> None:
            t0 = time.monotonic()
            mined = lv.mine(net, miner, 2, pause_ms=50)
            record_mined(mined)
            want = mined[-1]["hash"]
            got = A.wait_for_hash(net, [victim], want, timeout=l1_bound).get(victim)
            chosen.update({"reached": got is not None, "seconds": None if got is None else round(time.monotonic() - t0, 2), "bound_s": l1_bound, "mined_by": miner, "tip": want})
            say(f"  chosen peers while the attack is open: node {victim} {'reached' if got is not None else 'did NOT reach'} the tip node {miner} mined (bound {l1_bound} s)")

        attack = run_hostile_tool(net, victim, [script, "--samples", str(a.samples)], t, during=while_open)
        after = run_hostile_tool(net, victim, ["baseline", "--samples", str(a.samples)], t)
        verdict = hostile_leg_verdict(script, before, after, attack, chosen)
        res.setdefault("legs", {})[script] = {"baseline_before": before, "attack": attack, "baseline_after": after, "chosen_peer": chosen, "verdict": verdict}
        say(f"  {script}: {verdict['verdict']} (attacker sessions {verdict['attacker_sessions']}, stranger refused: {verdict.get('stranger_refused')}, honest median {verdict.get('honest_median_ms')} ms)")
        if verdict["verdict"] != "green":
            reds.append(f"{script}: {'; '.join(verdict['reasons'])}")
    if reds:
        raise Fail("hostile-peer is RED: " + " | ".join(reds))
