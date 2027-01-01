#!/usr/bin/env python3
"""Story 16.31 (D-823): the six liveness checks every ten-node leg of agc_live.py ends on, and the one place the harness reads the node's numbers.

    L1  the honest nodes are on one tip, equal to the last mined block, within T
    L2  every payment a node admitted reaches every pool within T (or is refused with a named reason), measured with mining PAUSED
    L3  a wiped node syncs within T
    L4  no honest peer is boxed or banned
    L5  the counters agree across the nodes
    L6  the drop counters are zero, or each one is explained

Rules this module keeps (the story's Boundaries):
* A bound T is a relation of node constants, written in the check's docstring and read from `agc_node --print-constants`, or 3x the slowest of at
  least three RECORDED passing runs, with the record file named (`testnet/results/story-16-31/bounds.json`). Never an argparse default, never a
  guess, never the 900 s outer timeout. A recorded bound with fewer than three runs is "not available", and a check that is "not available" is
  never counted as a pass.
* L1 always passes `want` (the last mined hash) and `stable >= 1 s`, and names every node it leaves out; an unnamed exclusion fails.
* L2 refuses to run while a miner is active: a payment carried in a block reaches a node without relay (agc_relay.rs says so), so mining hides
  a relay failure.
* L6 reads the drop counters of Story 16.30 and reports `not available: no drop counters` until the node has them.
* A leg skips a check only by name, with a reason, and the reason goes into its result JSON.
* Loopback is one operator: a ten-node run on one host is E3 for agreement, not the representative network AGC-12 level 3 asks for.

Every check is a pure function over injected readers, so `test_liveness.py` shows each one red on the bad reading of its row and green on the good
one. Nothing here clears I-9. [CANDIDATE]
"""
from __future__ import annotations

import datetime
import json
import re
import subprocess
import sys
import time
from pathlib import Path

sys.path.insert(0, str(Path(__file__).resolve().parent))
import agcnet as A  # noqa: E402

Fail = A.Fail

PASS, FAILED, NOT_AVAILABLE, SKIPPED = "pass", "fail", "not available", "skipped"
CHECKS = ("L1", "L2", "L3", "L4", "L5", "L6")
SCOPE = "loopback: one operator on one host. E3 for agreement, not the representative network AGC-12 level 3 asks for"
BOUNDS_FILE = A.ROOT / "testnet" / "results" / "story-16-31" / "bounds.json"
MIN_RECORDED_RUNS = 3
RECORDED_FACTOR = 3.0
STABLE_S = 1.0           # L1: the one tip must hold this long (a flapping tip is not convergence)

# --------------------------------------------------------------------------------------------------------------
# the node's numbers
# --------------------------------------------------------------------------------------------------------------
_CONSTANTS_CACHE: dict[tuple[str, str], dict[str, int]] = {}


def node_constants(node_bin: Path, network: str = "localnet") -> dict[str, int]:
    """`agc_node --print-constants --network <network>`, read ONCE per run and cached. The flag prints one JSON object and exits before any database,
    socket or key is opened. A binary that is missing, a non-zero exit or a body that is not a flat object of integers is a Fail."""
    key = (str(node_bin), network)
    if key not in _CONSTANTS_CACHE:
        if not Path(node_bin).exists():
            raise Fail(f"{node_bin} is missing: the harness reads every node-owned number from `agc_node --print-constants` "
                       f"(cd node && cargo build --release -p agc_node --bins)")
        try:
            r = subprocess.run([str(node_bin), "--print-constants", "--network", network], capture_output=True, text=True, timeout=60, cwd="/")
        except subprocess.TimeoutExpired as e:
            raise Fail(f"{node_bin} --print-constants did not finish within 60 s") from e
        if r.returncode != 0:
            raise Fail(f"{node_bin} --print-constants failed ({r.returncode}): {r.stderr.strip()[-300:]}")
        _CONSTANTS_CACHE[key] = parse_constants(r.stdout)
    return _CONSTANTS_CACHE[key]


def parse_constants(text: str) -> dict[str, int]:
    try:
        d = json.loads(text.strip().splitlines()[-1])
    except (ValueError, IndexError) as e:
        raise Fail(f"--print-constants did not print one JSON object: {text[:200]!r}") from e
    if not isinstance(d, dict) or not d or any(type(v) is not int for v in d.values()):
        raise Fail(f"--print-constants did not print a flat object of integers: {text[:200]!r}")
    return d


def need(consts: dict[str, int], *names: str) -> list[int]:
    """The named constants, or a Fail NAMING the first one the node did not print (before the network comes up, never mid-leg)."""
    out = []
    for n in names:
        if n not in consts:
            raise Fail(f"`agc_node --print-constants` lacks {n}: the harness asks the node for it and will not type its own copy")
        out.append(consts[n])
    return out


def seconds(consts: dict[str, int], name_ms: str) -> float:
    return need(consts, name_ms)[0] / 1000.0


# --------------------------------------------------------------------------------------------------------------
# bounds
# --------------------------------------------------------------------------------------------------------------
def recorded_bound(name: str, path: Path | None = None) -> tuple[float | None, str]:
    """3x the slowest of at least MIN_RECORDED_RUNS recorded passing runs, with the record files named: (T, source). (None, why) when the record does
    not exist or holds fewer runs: the check then measures, records, and reports `not available` (never a pass)."""
    path = path or BOUNDS_FILE
    try:
        rec = json.loads(path.read_text())[name]
        runs = [float(x) for x in rec["runs_s"]]
        files = list(rec["record_files"])
    except (OSError, ValueError, KeyError, TypeError):
        return None, f"no recorded bound `{name}` in {path.name}"
    if len(runs) < MIN_RECORDED_RUNS or not files:
        return None, f"`{name}` has {len(runs)} recorded run(s) in {path.name}, {MIN_RECORDED_RUNS} are needed"
    return RECORDED_FACTOR * max(runs), f"{RECORDED_FACTOR:g} x slowest of {len(runs)} recorded passing runs ({max(runs):g} s), record: {', '.join(files)}"


def row(check: str, status: str, bound_s: float | None, source: str, measured, nodes, **extra) -> dict:
    return {"check": check, "status": status, "T_s": None if bound_s is None else round(bound_s, 3), "T_source": source, "measured": measured,
            "nodes": sorted(nodes), **extra}


def skipped(check: str, reason: str) -> dict:
    if not reason or not reason.strip():
        raise Fail(f"{check} skipped with no reason: a leg may skip a check only by name, with a reason")
    return {"check": check, "status": SKIPPED, "reason": reason}


# --------------------------------------------------------------------------------------------------------------
# L1
# --------------------------------------------------------------------------------------------------------------
def l1_bound(consts: dict[str, int], bounds_path: Path | None = None) -> tuple[float | None, str]:
    """L1's T = agc_block_relay SEND_DEADLINE + 2 x agc_peer_sync POLL_INTERVAL + the block's apply (3x the slowest of three recorded one-block
    convergences, `block_apply_s` in bounds.json). The first two come from `--print-constants`; without the record T is None."""
    send = seconds(consts, "AGC_BLOCK_RELAY_SEND_DEADLINE_MS")
    poll = seconds(consts, "AGC_PEER_SYNC_POLL_INTERVAL_MS")
    apply_t, why = recorded_bound("block_apply_s", bounds_path)
    if apply_t is None:
        return None, why
    return send + 2 * poll + apply_t, f"SEND_DEADLINE {send:g} s + 2 x POLL_INTERVAL {poll:g} s + apply {apply_t:g} s ({why})"


def l1_convergence(consts: dict[str, int], read_tips, nodes: list[int], want: str, excluded: dict[int, str] | None = None, *,
                   outer_timeout: float = 120.0, bounds_path: Path | None = None, clock=time.monotonic, sleep=time.sleep, poll: float = 0.25) -> dict:
    """L1: every honest node (`nodes` minus the named exclusions) reports ONE tip hash, equal to `want` (the last mined block), and keeps doing so
    for STABLE_S seconds, within T. `read_tips(nodes)` returns {node: {"hash": str, "height": int} | None}. `want` is required (a convergence on
    some hash proves nothing about the block just mined) and every exclusion carries a reason (an unnamed one fails)."""
    if not want or not isinstance(want, str):
        raise Fail("L1 needs `want`, the last mined block's hash: a convergence on an unnamed tip is a false green")
    excluded = dict(excluded or {})
    for i, why in excluded.items():
        if not why or not str(why).strip():
            raise Fail(f"L1: node {i} is excluded with no reason: an exclusion must be named, with its reason")
    honest = [i for i in nodes if i not in excluded]
    if not honest:
        raise Fail("L1: every node is excluded; there is nothing to check")
    T, source = l1_bound(consts, bounds_path)
    limit = outer_timeout if T is None else max(T, 0.0)
    t0 = clock()
    since = None
    reached_at = None
    last = {}
    while True:
        last = read_tips(honest)
        hashes = {(v or {}).get("hash") for v in last.values()}
        good = all(last.get(i) for i in honest) and hashes == {want}
        now = clock()
        if good:
            since = since if since is not None else now
            if now - since >= STABLE_S:
                reached_at = since - t0
                break
        else:
            since = None
        if now - t0 > limit + STABLE_S:
            break
        sleep(poll)
    extra = {"excluded": {str(i): w for i, w in sorted(excluded.items())}, "want": want, "stable_s": STABLE_S}
    if reached_at is None:
        seen = {i: ((v or {}).get("hash") or "DOWN")[:10] for i, v in sorted(last.items())}
        return row("L1", FAILED, T if T is not None else limit, source if T is not None else f"outer limit {limit:g} s; {source}", None, honest,
                   detail=f"not on one tip equal to {want[:10]} within {limit:g} s: {seen}", **extra)
    if T is None:
        return row("L1", NOT_AVAILABLE, None, source, round(reached_at, 2), honest,
                   detail="converged, but T has no recorded basis yet, so this is not counted as a pass", **extra)
    status = PASS if reached_at <= T else FAILED
    return row("L1", status, T, source, round(reached_at, 2), honest, **({"detail": f"converged after {reached_at:.1f} s, T is {T:.1f} s"} if status == FAILED else {}), **extra)


# --------------------------------------------------------------------------------------------------------------
# L2
# --------------------------------------------------------------------------------------------------------------
def l2_bound(consts: dict[str, int]) -> tuple[float, str]:
    """L2's T = (MAX_ATTEMPTS - 1) x (SEND_DEADLINE + RETRY_DELAY) + SEND_DEADLINE of agc_relay (about 31 s at 10 s / 3 / 500 ms), all from the node."""
    attempts, = need(consts, "AGC_RELAY_MAX_ATTEMPTS")
    send = seconds(consts, "AGC_RELAY_SEND_DEADLINE_MS")
    delay = seconds(consts, "AGC_RELAY_RETRY_DELAY_MS")
    t = (attempts - 1) * (send + delay) + send
    return t, f"({attempts} - 1) x (SEND_DEADLINE {send:g} s + RETRY_DELAY {delay:g} s) + SEND_DEADLINE {send:g} s of agc_relay"


def l2_relay(consts: dict[str, int], payments: list[dict], nodes: list[int], read_status, miner_active, refusals: dict | None = None, *,
             clock=time.monotonic, sleep=time.sleep, poll: float = 0.5) -> dict:
    """L2: each payment in `payments` ([{"id": str, "admitted_by": node}]) is `pending` on EVERY node of `nodes` within T, or is refused there with a
    NAMED reason (`refusals[(id, node)]`). `read_status(node, payment_id)` returns the wallet tool's status dict. `miner_active()` must be False: a
    block carries a payment to a node with no relay, so a leg that mines hides a relay failure; the check refuses to run instead of passing."""
    if miner_active():
        raise Fail("mining is active: L2 would hide relay (a block carries a payment to a node without relay); the leg must pause mining first")
    if not payments:
        raise Fail("L2 was given no payment: nothing was offered, so nothing was measured")
    refusals = refusals or {}
    T, source = l2_bound(consts)
    t0 = clock()
    states: dict[tuple[str, int], str] = {}
    reached: dict[str, float] = {}
    while True:
        for p in payments:
            for i in nodes:
                if (p["id"], i) in states and states[(p["id"], i)] in ("pending", "refused"):
                    continue
                if (p["id"], i) in refusals and str(refusals[(p["id"], i)]).strip():
                    states[(p["id"], i)] = "refused"
                    continue
                states[(p["id"], i)] = str((read_status(i, p["id"]) or {}).get("state"))
            if all(states.get((p["id"], i)) in ("pending", "refused") for i in nodes):
                reached.setdefault(p["id"], clock() - t0)
        if len(reached) == len(payments) or clock() - t0 > T:
            break
        sleep(poll)
    missing = [(p["id"], i, states.get((p["id"], i))) for p in payments for i in nodes if states.get((p["id"], i)) not in ("pending", "refused")]
    named = {f"{pid}@{i}": str(why) for (pid, i), why in refusals.items() if states.get((pid, i)) == "refused"}
    measured = {"payments": len(payments), "reached_all_s": {k: round(v, 2) for k, v in reached.items()}, "refused": named}
    if missing:
        pid, i, st = missing[0]
        return row("L2", FAILED, T, source, measured, nodes,
                   detail=f"payment {pid} admitted by node {payments[[p['id'] for p in payments].index(pid)].get('admitted_by')} was neither pending nor refused "
                          f"on node {i} within {T:g} s (state {st!r}); {len(missing)} (payment, node) pair(s) in all")
    slowest = max(reached.values())
    return row("L2", PASS if slowest <= T else FAILED, T, source, measured, nodes)


# --------------------------------------------------------------------------------------------------------------
# L3
# --------------------------------------------------------------------------------------------------------------
def l3_wiped_sync(synced_s: float | None, victim: int, reached_want: bool, bounds_path: Path | None = None, bound_name: str = "wiped_sync_s") -> dict:
    """L3: a wiped node holds the tip hash within T, T = 3x the slowest of at least three recorded passing runs (`wiped_sync_s`; 74.3 s is one of them).
    The leg's `--sync-timeout` (900 s) is an outer limit and is never the pass condition."""
    # Story 16.32: the production slow-node run is judged against ITS OWN recorded runs (`bound_name`, in its own bounds file), never against the fast
    # profile's: a node without JIT on one core is slower by a factor, and a bound from the fast runs would be red on every honest slow run.
    T, source = recorded_bound(bound_name, bounds_path)
    if not reached_want or synced_s is None:
        return row("L3", FAILED, T, source, None, [victim], detail=f"wiped node {victim} did not hold the tip hash")
    if T is None:
        return row("L3", NOT_AVAILABLE, None, source, round(synced_s, 1), [victim], detail="synced, but T has no recorded basis yet; not counted as a pass")
    return row("L3", PASS if synced_s <= T else FAILED, T, source, round(synced_s, 1), [victim],
               **({"detail": f"node {victim} took {synced_s:.1f} s, T is {T:.1f} s"} if synced_s > T else {}))


# --------------------------------------------------------------------------------------------------------------
# L4
# --------------------------------------------------------------------------------------------------------------
# What the node writes (agc_peer_sync.rs `End::NoWork`: the box; the ban lines the prune leg already refused). Each pattern is checked against a sample
# copied from the node's source (a positive control: the pattern matches it once), so a reworded log line makes the check fail, not pass vacuously.
L4_PATTERNS = {
    "box": re.compile(r"[^\n]*its claims read NotHeavier for[^\n]*"),
    "ban": re.compile(r"[^\n]*(?:banned for|BanPolicy)[^\n]*"),
}
L4_SAMPLES = {
    "box": "peer abc: no verified progress in 15s; it loses the sync gate and its claims read NotHeavier for 3600s (not a ban)",
    "ban": "peer abc was banned for 3600s",
}
L4_SEED_REFUSAL = re.compile(r"[^\n]*prune[sd] below \d+[^\n]*")      # an honest pruning peer's answer (Story 6.4): counted and recorded, not a fault


def l4_positive_control() -> None:
    for name, pat in L4_PATTERNS.items():
        if len(pat.findall(L4_SAMPLES[name])) != 1:
            raise Fail(f"L4's {name} pattern no longer matches its sample line once: the node's log line moved, and a check that reads logs must not pass vacuously")


# A box of a node the leg itself stopped: the warning's time, and the peer it names. Excused only between the stop and the new process's start plus the grace.
BOX_LINE = re.compile(r"^(\d{4}-\d\d-\d\d \d\d:\d\d:\d\d\.\d+) .*?\bsync\.no_work_box: .*?last: peer ([0-9a-f]+):")
STOP_GRACE = datetime.timedelta(seconds=2)


def log_time(stamp: str) -> datetime.datetime:
    head, frac = stamp.split(".")
    return datetime.datetime.strptime(f"{head}.{frac[:6]}", "%Y-%m-%d %H:%M:%S.%f")


def excuse_of(line: str, stops: list[dict]) -> dict | None:
    """The record of why this log line is excused, or None. A stop with no new process start excuses nothing."""
    m = BOX_LINE.search(line)
    if not m:
        return None
    at, peer = log_time(m[1]), m[2]
    for s in stops:
        if s["node_id"] == peer and s["start_at"] and log_time(s["stop_at"]) <= at <= log_time(s["start_at"]) + STOP_GRACE:
            return {"line": line[:300], "peer_node": s["node"], "stop_at": s["stop_at"], "start_at": s["start_at"],
                    "reason": f"leg {s['leg']} stopped node {s['node']}: the peer named went away"}
    return None


def excused_boxes(nodes: list[int], read_log, stops: list[dict]) -> dict[int, list[dict]]:
    found = {}
    for i in nodes:
        hits = [e for line in (read_log(i) or "").splitlines() if (e := excuse_of(line, stops))]
        if hits:
            found[i] = hits
    return found


def l4_no_box_or_ban(nodes: list[int], read_log, drop_counters=None, stops: list[dict] | None = None) -> dict:
    """L4: over the leg, boxes, bans and seed refusals against honest peers are 0, T = 0 (no timing). `read_log(node)` returns the text the node logged
    SINCE THE LEG BEGAN, or None when the log file is missing (a missing log is a Fail: the check would pass vacuously). Boxes are in the log only today
    (no counter); `drop_counters`, when the node has them, is not used here. An honest pruning peer's `pruned below F` answer is recorded, not failed."""
    l4_positive_control()
    found: dict[str, dict[int, list[str]]] = {"box": {}, "ban": {}}
    excused: dict[str, list[dict]] = {}
    refusals = 0
    for i in nodes:
        text = read_log(i)
        if text is None:
            raise Fail(f"L4: node {i}'s log is missing: the check would pass vacuously")
        for name, pat in L4_PATTERNS.items():
            hits = []
            for h in pat.findall(text):
                why = excuse_of(h, stops or []) if name == "box" else None
                if why:
                    excused.setdefault(str(i), []).append(why)
                else:
                    hits.append(h[:200])
            if hits:
                found[name][i] = hits[:3]
        refusals += len(L4_SEED_REFUSAL.findall(text))
    measured = {"boxes": sum(len(v) for v in found["box"].values()), "bans": sum(len(v) for v in found["ban"].values()), "pruned_refusals_logged": refusals}
    if excused:
        measured["excused_boxes"] = sum(len(v) for v in excused.values())
    if found["box"] or found["ban"]:
        first = next((n, i, h[0]) for n in ("box", "ban") for i, h in found[n].items())
        return row("L4", FAILED, 0, "0: an honest peer is never boxed or banned (the story's table)", measured, nodes, excused=excused,
                   detail=f"node {first[1]} logged a {first[0]}: {first[2]}", examples={n: {str(i): h for i, h in d.items()} for n, d in found.items() if d})
    return row("L4", PASS, 0, "0: an honest peer is never boxed or banned (the story's table)", measured, nodes, source_of_count="log lines, with a positive control", excused=excused)


# --------------------------------------------------------------------------------------------------------------
# L5
# --------------------------------------------------------------------------------------------------------------
def l5_agreement(nodes: list[int], read_tips, read_foundation, read_counters) -> dict:
    """L5: the counters agree across the nodes, exactly: every node is at one common height with one tip hash (the header binds `note_root`, so one hash is one
    note root), reports one Foundation digest, and gives every city the same (demurrage_in, outflow). `read_counters(nodes)` returns
    {node: {city: (demurrage_in, outflow)}} for ALL cities read at that tip."""
    tips = read_tips(nodes)
    if not all(tips.get(i) for i in nodes):
        return row("L5", FAILED, None, "exact equality", None, nodes, detail=f"a node does not answer: {sorted(i for i in nodes if not tips.get(i))}")
    heights = {t["height"] for t in tips.values()}
    hashes = {t["hash"] for t in tips.values()}
    if len(heights) != 1 or len(hashes) != 1:
        return row("L5", FAILED, None, "exact equality", None, nodes, detail=f"no common height: {{{', '.join(f'n{i}:{t['height']}/{t['hash'][:6]}' for i, t in sorted(tips.items()))}}}")
    height = heights.pop()
    foundations = {i: (read_foundation(i) or {}) for i in nodes}
    digests = {i: f.get("digest") for i, f in foundations.items()}
    bad_f = [i for i in nodes if not isinstance(digests[i], str) or not digests[i] or foundations[i].get("tip_height") != height]
    if bad_f:
        return row("L5", FAILED, None, "exact equality", None, nodes, detail=f"Foundation read missing or not at height {height} on nodes {bad_f}")
    if len(set(digests.values())) != 1:
        return row("L5", FAILED, None, "exact equality", None, nodes, detail=f"Foundation digests differ at height {height}: {{{', '.join(f'n{i}:{d[:8]}' for i, d in sorted(digests.items()))}}}")
    counters = read_counters(nodes)
    ref_node = nodes[0]
    ref = counters[ref_node]
    for i in nodes[1:]:
        got = counters[i]
        if set(got) != set(ref):
            odd = sorted(set(got) ^ set(ref))
            return row("L5", FAILED, None, "exact equality", None, nodes,
                       detail=f"city {odd[0]}: node {ref_node} reports {'a counter' if odd[0] in ref else 'none'}, node {i} reports {'a counter' if odd[0] in got else 'none'} "
                              f"({len(odd)} cities differ in which carry a counter; node {i} reports {len(got)}, node {ref_node} reports {len(ref)})")
        diff = [c for c in sorted(ref) if tuple(got[c]) != tuple(ref[c])]
        if diff:
            c = diff[0]
            return row("L5", FAILED, None, "exact equality", None, nodes,
                       detail=f"city {c}: node {ref_node} says {tuple(ref[c])}, node {i} says {tuple(got[c])} ({len(diff)} cities differ)")
    return row("L5", PASS, None, "exact equality", {"height": height, "tip": hashes.pop()[:12], "cities_nonzero": len(ref), "foundation_digest": digests[ref_node][:12]}, nodes)


# --------------------------------------------------------------------------------------------------------------
# L6
# --------------------------------------------------------------------------------------------------------------
# The node's own table (node/applications/agc_node/src/drop_counters.rs `Kind`): these are put off or replaced, not lost. L6 records them and does not judge them.
NOT_DROPS = frozenset({"relay.deferred", "block_relay.over_frame", "block_relay.superseded", "block_relay.catching_up", "sync.gate_busy", "sync.set_aside"})
# The legs that attack, and the only counters they have a derived bound for. A block is offered to each other node at most once, so per node `no_permit` and
# `send_failed` cannot pass (blocks this leg mined) x (nodes - 1) (agc_block_relay.rs `dispatch_block`). Every other counter must stay 0.
ATTACK_LEGS = ("pow-legs", "hostile-peer", "eclipse", "checkpoint-door")
PER_BLOCK_PER_PEER = ("block_relay.no_permit", "block_relay.send_failed")


# The legs that mine a whole chain at once (prune; partition-heal past the cap) do it far faster than a chain runs: several blocks a second, a real one
# being about a minute apart. These counters move from that speed alone. For them L6 judges what was ADDED after a reading taken when the mass mining
# ended, over the rest of the leg, which ends on PACED_BLOCKS spaced blocks. Every other counter is judged from the start of the leg, as in any leg.
SPEED_COUNTERS = {
    "block_relay.no_permit": "a node has 16 sends in flight at most, 4 to a peer; blocks that come faster than the sends end find them all taken",
    "block_relay.send_failed": "a push waits at its receiver behind the blocks before it and can outlast its deadline",
    "block_relay.tip_unreadable": "the tip read waits behind the blocks being applied and can outlast its limit",
}
# The spaced blocks: 5 s apart is still about twelve times a real chain's pace, and far longer than a push between two nodes of one machine takes, so a
# node that skips or fails one then has a fault that speed does not explain.
PACED_BLOCKS = 6
PACED_PAUSE_MS = 5_000


def attack_bounds_for(leg: str, blocks_mined: int, nodes: int) -> dict[str, int]:
    return {name: blocks_mined * (nodes - 1) for name in PER_BLOCK_PER_PEER} if leg in ATTACK_LEGS else {}


def l6_drops(nodes: list[int], read_drops, attack_bounds: dict | None = None, excused: dict[int, list[dict]] | None = None, read_added=None) -> dict:
    """L6: the drop counters of Story 16.30 are zero in an honest leg, or each one is explained: `attack_bounds` is {counter: stated bound} for an attack leg.
    `read_drops(node)` returns {counter: int} or None when the node has no drop counters: then the check reports `not available`, and is never a pass.
    `read_added(node)`, in a leg that mass-mines, returns what moved since the mass mining ended, or None for a node with no such reading: then the node is
    judged on the whole leg. Only SPEED_COUNTERS are judged on it; the row records both numbers."""
    reads = {i: read_drops(i) for i in nodes}
    if any(r is None for r in reads.values()):
        return row("L6", NOT_AVAILABLE, None, "Story 16.30's drop counters", None, nodes, detail="not available: no drop counters")
    attack_bounds = attack_bounds or {}
    excused = excused or {}
    lines = {str(i): len(v) for i, v in sorted(excused.items())}
    added = {i: a for i in nodes if read_added and (a := read_added(i)) is not None}
    extra = {"added_since_mass_mining": {str(i): {n: a.get(n, 0) for n in sorted(SPEED_COUNTERS)} for i, a in sorted(added.items())}} if added else {}
    over = []
    for i, r in sorted(reads.items()):
        for name, v in sorted(r.items()):
            if name == "sync.no_work_box":
                v -= len(excused.get(i, []))         # only what a readable line shows: warnings are rate-limited, and the rest is not excused
            if name in SPEED_COUNTERS and i in added:
                v = added[i].get(name, 0)
            if name not in NOT_DROPS and v > attack_bounds.get(name, 0):
                over.append((i, name, v, attack_bounds.get(name, 0)))
    measured = {str(i): r for i, r in sorted(reads.items())}
    if over:
        i, name, v, b = over[0]
        when = " added since the mass mining" if name in SPEED_COUNTERS and i in added else ""
        return row("L6", FAILED, 0, "0 in honest legs; a stated bound in attack legs", measured, nodes,
                   detail=f"node {i}: {name} = {v}{when}, bound {b} ({len(over)} counter(s) over)", excused_lines=lines, **extra)
    return row("L6", PASS, 0, "0 in honest legs; a stated bound in attack legs", measured, nodes, excused_lines=lines, **extra)


# --------------------------------------------------------------------------------------------------------------
# the legs: what each one skips, by name, and why
# --------------------------------------------------------------------------------------------------------------
NO_PAYMENT_WINDOW = "no payment was offered in a quiet window by this leg: L2 runs at the checkpoint of a leg that offers one (relay, relay-compact, payment)"
NO_WIPE = "this leg wipes no node"
HOSTILE = "hostile peers are boxed and banned by design here, and the leg's own assertions say which node ends on which branch"
NO_MINED = "this leg mined no block through mine(), so there is no `want`"

# Every leg of the CLI is named here, with the checks it skips. A leg missing from this table fails `test_liveness`: no leg may end without them.
LEG_SKIPS: dict[str, dict[str, str]] = {
    "propagate": {"L2": NO_PAYMENT_WINDOW, "L3": NO_WIPE},
    "partition-heal": {"L2": NO_PAYMENT_WINDOW, "L3": NO_WIPE},
    "restart": {"L2": NO_PAYMENT_WINDOW, "L3": NO_WIPE},
    "foundation-signer": {"L2": NO_PAYMENT_WINDOW, "L3": NO_WIPE},
    "payment": {"L3": NO_WIPE},
    "mechanism4": {"L2": NO_PAYMENT_WINDOW, "L3": NO_WIPE},
    "mechanism3": {"L2": NO_PAYMENT_WINDOW, "L3": NO_WIPE},
    "relay": {"L3": NO_WIPE},
    "mvp": {"L2": NO_PAYMENT_WINDOW, "L3": NO_WIPE},
    "young-city-cap": {"L2": NO_PAYMENT_WINDOW, "L3": NO_WIPE},
    "prune": {"L2": NO_PAYMENT_WINDOW},
    "pair-restore": {"L2": NO_PAYMENT_WINDOW, "L3": NO_WIPE},
    "term-boundary": {"L2": NO_PAYMENT_WINDOW, "L3": NO_WIPE},
    "authority-sign": {"L2": NO_PAYMENT_WINDOW, "L3": NO_WIPE},
    "authority-hybrid": {"L2": NO_PAYMENT_WINDOW, "L3": NO_WIPE},
    "sync-pieces": {"L2": NO_PAYMENT_WINDOW, "L3": "the victim is restarted with its data, not wiped: the leg times it itself"},
    "relay-compact": {"L3": NO_WIPE},
    "hostile-peer": {"L2": NO_PAYMENT_WINDOW, "L3": NO_WIPE},
    "list-activation": {"L2": NO_PAYMENT_WINDOW, "L3": "the two restarted nodes keep their data and are timed by the leg itself; no node is wiped"},
    "wallet-live": {"L2": NO_PAYMENT_WINDOW, "L3": NO_WIPE},
    "pow-legs": {"L2": NO_PAYMENT_WINDOW, "L3": "when leg E runs, its control node is wiped and header-synced from genesis and the leg judges it itself (its next-height answer equals the ten's); otherwise (a `--legs` subset of pow_legs.py, `--pow-legs` of agc_live.py, without E, or no cap read) no node is wiped by the legs except, when leg C runs, a loser that did not report stuck, which agc_attack.past_cap_recovery resyncs from scratch and times itself"},
    "checkpoint-door": {"L1": HOSTILE, "L2": NO_PAYMENT_WINDOW, "L3": NO_WIPE, "L4": HOSTILE, "L5": HOSTILE},
    "eclipse": {"L1": HOSTILE, "L2": NO_PAYMENT_WINDOW, "L3": "the leg times its victim's resync itself; the victim is a hostile-seeded node", "L4": HOSTILE, "L5": HOSTILE},
}
# `all` runs these four, each ended with the checks on its own entry above.
ALL_LEGS = ("propagate", "partition-heal", "restart", "foundation-signer")


def plan_for(leg: str, extra_skips: dict[str, str] | None = None) -> dict[str, str]:
    if leg not in LEG_SKIPS:
        raise Fail(f"leg {leg!r} has no entry in liveness.LEG_SKIPS: every leg ends on the liveness checks, or skips each one by name with a reason")
    plan = dict(LEG_SKIPS[leg])
    plan.update(extra_skips or {})
    for c, why in plan.items():
        if c not in CHECKS:
            raise Fail(f"{leg}: skips unknown check {c!r}")
        skipped(c, why)
    return plan


def end_of_leg(leg: str, consts: dict[str, int], readers: dict, *, want: str | None, nodes: list[int], skips: dict[str, str] | None = None,
               l1_excluded: dict[int, str] | None = None, l3: dict | None = None, l2: dict | None = None, l2_row: dict | None = None,
               attack_bounds: dict | None = None, checkpoint: str = "end") -> dict:
    """Run every check the leg has not skipped by name, and return the `liveness` block for its result JSON:
    {"leg", "checkpoint", "scope", "checks": {L1..L6: row}, "skipped": {...}, "verdict"}. The verdict is `fail` when any check failed, `incomplete` when none
    failed but one was `not available` (it is never counted as a pass), else `pass`. `l3` = {"victim", "synced_s", "reached"} when the leg wiped a node;
    `l2` = {"payments", "refusals"} when it has a quiet window now, or `l2_row` (the row of a checkpoint L2 it already ran in that window). A check whose input the leg did not supply is a Fail of the harness, not a silent skip."""
    plan = plan_for(leg, skips)
    stops = readers["stops"]() if "stops" in readers else []
    out: dict[str, dict] = {}
    for c in CHECKS:
        if c in plan:
            out[c] = skipped(c, plan[c])
    if "L1" not in out:
        if want is None:
            out["L1"] = skipped("L1", NO_MINED)
        else:
            out["L1"] = l1_convergence(consts, readers["tips"], nodes, want, l1_excluded, outer_timeout=readers.get("outer_timeout", 120.0))
    if "L2" not in out:
        if l2_row:
            out["L2"] = l2_row
        elif l2:
            out["L2"] = l2_relay(consts, l2["payments"], nodes, readers["status"], readers["miner_active"], l2.get("refusals"))
        else:
            raise Fail(f"{leg}: L2 is not skipped by name and no quiet-window payments were given")
    if "L3" not in out:
        if not l3:
            raise Fail(f"{leg}: L3 is not skipped by name and no wiped node was given")
        out["L3"] = l3_wiped_sync(l3["synced_s"], l3["victim"], l3["reached"], l3.get("bounds_path"), l3.get("bound_name", "wiped_sync_s"))
    if "L4" not in out:
        out["L4"] = l4_no_box_or_ban(nodes, readers["log"], stops=stops)
    if "L5" not in out:
        out["L5"] = l5_agreement(nodes, readers["tips"], readers["foundation"], readers["counters"])
    if "L6" not in out:
        out["L6"] = l6_drops(nodes, readers["drops"], attack_bounds, excused_boxes(nodes, readers["log"], stops) if stops else None, readers.get("drops_added"))
    failed = [c for c, r in out.items() if r["status"] == FAILED]
    unavailable = [c for c, r in out.items() if r["status"] == NOT_AVAILABLE]
    verdict = "fail" if failed else ("incomplete" if unavailable else "pass")
    return {"leg": leg, "checkpoint": checkpoint, "scope": SCOPE, "checks": out, "stops": stops,
            "skipped": {c: r["reason"] for c, r in out.items() if r["status"] == SKIPPED}, "not_available": unavailable, "failed": failed, "verdict": verdict}


def failure_line(block: dict) -> str:
    """The line a red leg ends with: each failed check BY NAME with its detail."""
    return "; ".join(f"liveness {c} ({block['leg']}, {block['checkpoint']}): {block['checks'][c].get('detail', 'failed')}" for c in block["failed"])
