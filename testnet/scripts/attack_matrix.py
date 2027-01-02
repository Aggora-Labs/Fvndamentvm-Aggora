#!/usr/bin/env python3
"""Story 20.22a (D-834): THE ATTACK MATRIX. The gate and stream attacks of Stories 20.8 and 20.9, each with ONE honest peer and N hostile identities, an
honest control and a red control, the time to the honest block against the bound Story 20.10 states, and the victim's memory, tables and processor time.

It runs the existing tools and adds none: `addr_net.py` (20.7, real addresses), `hostile_serve.py` (20.8) and `push_squat.py` (20.9) for the serving scripts,
`agc_hostile_peer stream-drip` / `stream-probe` for the streams, and `agc_attack.stream_release_verdict` for DW-1144.

  python3 testnet/scripts/attack_matrix.py --list                 the table
  python3 testnet/scripts/attack_matrix.py --leg stream-pin       one leg (repeatable); a fresh network, torn down however it ends
  python3 testnet/scripts/attack_matrix.py --all                  every leg of `agc_attack.ATTACK_MATRIX_TIER`, in that order
  python3 testnet/scripts/attack_matrix.py --summary              the markdown table of the result files

Story 20.22b adds the connection legs (`connection_legs.py`): their rows carry a `runner`.

Story 27.6: `--honest-peer JSON --out DIR` puts the ONE honest peer outside the containers (on this or another machine, behind a link shaper); all
ten containers but the victim are stopped. `two_host_session.py` starts that peer and writes the JSON. Only `stream-pin`, `stream-drip`,
`identity-churn` and `gate-chain` take it; the leg then also fails when the victim bans or boxes that peer. `gate-chain` then runs as
`gate_chain_external.py` says, not on loopback.

Results: testnet/results/story-20-22/<leg>.json. Exit status of a run: 0 every leg passed, 1 a leg failed, 2 a leg was invalid, was not run or broke.

TWO KINDS OF NETWORK, and a result is only what its kind can show.
  addr      Story 20.7's containers: real distinct addresses, the per-address limits live. Eight of the ten nodes are STOPPED before the leg, so the victim
            (node 9) has exactly ONE honest peer (node 0), which it dialled.
  loopback  three agc_node processes (20.8): `loopback: address limits exempt`. NOT an address-mode result.

`[CANDIDATE]`; nothing clears I-9. One machine, one operator: nothing here shows propagation or independence.
"""
from __future__ import annotations

import argparse
import ipaddress
import json
import os
import re
import signal
import subprocess
import sys
import threading
import time
from concurrent.futures import ThreadPoolExecutor
from pathlib import Path

HERE = Path(__file__).resolve().parent
REPO = HERE.parents[1]
sys.path.insert(0, str(HERE))
import addr_net as AN  # noqa: E402
import agc_attack as AT  # noqa: E402
import hold_network as HN  # noqa: E402
import hostile_serve as HS  # noqa: E402
import liveness as LV  # noqa: E402
import push_squat as PS  # noqa: E402
import stream_drip as SD  # noqa: E402

RESULTS = REPO / "testnet" / "results" / "story-20-22"
SCRATCH = Path.home() / "scratch-tmp" / "agc-matrix"
EXEMPT = "loopback: address limits exempt"
WHY_LOOPBACK = ("the launcher needs three processes: a donor whose chain prefix is copied into the target and the honest node, and a console (tmux) in which the target "
                "is told to `dial-peer` the honest node only once the attack is armed; the address network's containers take no console command, and one tool "
                "process has one listen address")
# This tool's own numbers (test_liveness.Guard reads module-level integer literals as node-owned: they live in dicts).
CFG = {"nodes": 10, "chain": 1500, "hostile_addresses": 4, "streams_per_address": 4, "sample_every_s": 3, "setup_wait_s": 240, "dial_lasts_s": 10, "probe_early_s": 2,
       "probe_mid_s": 40, "probe_late_s": 75, "drip_last_probe_s": 175, "drip_period_s": 59, "never_read_period_s": 100000, "after_probe_s": 20,
       "gate_blocks": 5, "stream_blocks": 1, "history_blocks": 5, "loopback_timeout_s": 1500, "rpc_client_deadline_s": 120, "probe_slack_s": 5,
       "external_setup_wait_s": 900}      # Story 27.6: the victim syncs the whole chain across a slowed link

SOURCES = {"gate": REPO / "node" / "applications" / "agc_node" / "src" / "agc_sync_gate.rs",
           "poll": REPO / "node" / "applications" / "agc_node" / "src" / "agc_peer_sync.rs",
           "slots": REPO / "node" / "base_layer" / "core" / "src" / "base_node" / "sync" / "agc_sync" / "push_slots.rs"}


# ---------------------------------------------------------------------------------------------------------------------------------------------
# the table
# ---------------------------------------------------------------------------------------------------------------------------------------------
def _row(name, network, ids, addresses, honest_control, red_control, verdict, **extra) -> dict:
    return {"name": name, "network": network, "network_note": "" if network == "addr" else f"{EXEMPT}. Why loopback: {WHY_LOOPBACK}",
            "hostile_ids": ids, "hostile_addresses": addresses, "honest_control": honest_control, "red_control": red_control, "verdict": verdict,
            "result": f"{name}.json", **extra}


_STREAM_CONTROL = "before the attack: a fresh stranger is served a stream and the honest block reaches the victim"
_ALONE = "the same three-process network with NO hostile peer: the time to the honest block (one run, shared by the serving legs)"
_STRANGER = "the HONEST node dials the target instead: an inbound stranger, so no defence for a peer the target chose applies to it"
_INSIDE = "the same judge, given the probe taken INSIDE the idle limit as its late probe, must read fail"
_NEWCOMER = "an honest newcomer on another address syncs from the victim with no attack, and the block with no attack"
_OWN_ADDRESS = "the same honest stream probe made from an ATTACKING address must be refused"

TABLE = (
    _row("stream-pin", "addr", 12, 8, _STREAM_CONTROL, _INSIDE, "agc_attack.stream_release_verdict + honest_block_verdict", period="never_read"),
    _row("stream-drip", "addr", 12, 8, _STREAM_CONTROL, _INSIDE, "agc_attack.stream_release_verdict + honest_block_verdict", period="drip"),
    _row("push-squat", "loopback", 10, 1, _ALONE, _STRANGER,
         "push_squat verdict + push_squat.compare_control"),
    _row("tip-flood", "loopback", 10, 1, _ALONE, _STRANGER, "agc_hostile_peer flood_verdict + push_squat.compare_control"),
    _row("junk-pieces", "loopback", 1, 1, _ALONE, _STRANGER, "agc_hostile_peer junk_verdict + push_squat.compare_control",
         ids_fixed="the tool plays junk pieces from ONE identity (no flag)"),
    _row("header-replay", "loopback", 10, 1, _ALONE, _STRANGER, "agc_hostile_peer replay_verdict + push_squat.compare_control"),
    _row("gate-chain", "loopback", 10, 1, _ALONE, _STRANGER, "agc_hostile_peer chain_verdict + push_squat.compare_control",
         not_covered="no identity churn inside the chain (the tool churns only in tip-flood)"),
    _row("configured-peer", "addr", 12, 8, "the stream-pin leg (same attack, no setting) and the block with no attack", _INSIDE,
         "agc_attack.stream_release_verdict + honest_block_verdict", period="never_read", setting="force_sync_peers"),
    _row("pinned-peer", "addr", 12, 8, "the stream-pin leg (same attack, no setting) and the block with no attack", _INSIDE,
         "agc_attack.stream_release_verdict + honest_block_verdict", period="never_read", setting="pinned_peers"),
    # Story 20.22b: the connection legs (connection_legs.py)
    _row("listener-slow-one-address", "addr", 40, 1, _NEWCOMER, _OWN_ADDRESS, "connection_legs.listener_leg_verdict", runner="listener", attack="raw",
         story="20.22b", one_address_because="the per-address handshake guard is what is asked"),
    _row("listener-slow-fleet", "addr", 1200, 30, _NEWCOMER, _OWN_ADDRESS, "connection_legs.listener_leg_verdict", runner="listener", attack="raw", story="20.22b"),
    _row("listener-32", "addr", 40, 1, _NEWCOMER, _OWN_ADDRESS, "connection_legs.listener_leg_verdict", runner="listener", attack="established",
         story="20.22b", one_address_because="the per-address connection cap is what is asked"),
    _row("listener-500", "addr", 528, 16, _NEWCOMER, _OWN_ADDRESS, "connection_legs.listener_leg_verdict", runner="listener", attack="established", story="20.22b"),
    _row("identity-churn", "addr", 12, 3, "the honest block with no attack", "identity_churn's judge on a PAUSED victim must read fail",
         "connection_legs.churn_leg_verdict", runner="churn", story="20.22b", ids_note="12 fresh identities a cycle"),
    _row("serve-drain", "addr", 12, 8, "a newcomer with no attack, three times (the median), and the block with no attack",
         "the same drain with the newcomer a STRANGER (not pinned) must be held back", "connection_legs.drain_leg_verdict", runner="drain", story="20.22b"),
)


def row(name: str) -> dict:
    for r in TABLE:
        if r["name"] == name:
            return r
    raise AN.Fail(f"no leg {name!r} in the table ({', '.join(r['name'] for r in TABLE)})")


def table_problems(table=TABLE, tier=AT.ATTACK_MATRIX_TIER) -> list[str]:
    """PURE. Every row is complete, the table is the tier in the tier's order, and a loopback row never reads as an address-mode result."""
    bad = []
    if [r.get("name") for r in table] != list(tier):
        bad.append(f"the table {[r.get('name') for r in table]} is not the tier {list(tier)}")
    for r in table:
        for key in ("name", "network", "hostile_ids", "hostile_addresses", "honest_control", "red_control", "verdict", "result"):
            if not r.get(key):
                bad.append(f"{r.get('name')}: no {key}")
        if r.get("network") not in ("addr", "loopback"):
            bad.append(f"{r.get('name')}: unknown network {r.get('network')!r}")
        if r.get("network") == "loopback" and EXEMPT not in r.get("network_note", ""):
            bad.append(f"{r.get('name')}: a loopback leg is not marked `{EXEMPT}`")
        if r.get("network") == "addr" and (r.get("hostile_ids", 0) < 10 or (r.get("hostile_addresses", 0) < 3 and not r.get("one_address_because"))):
            bad.append(f"{r.get('name')}: an address leg needs at least 10 identities from at least 3 addresses")
    return bad


# ---------------------------------------------------------------------------------------------------------------------------------------------
# pure judges
# ---------------------------------------------------------------------------------------------------------------------------------------------
def require_address_victim(victim: dict) -> None:
    """An address leg never runs against loopback: every address-keyed limit is exempt there (20.7)."""
    ip = ipaddress.ip_address(victim.get("v4", "127.0.0.1"))
    if ip.is_loopback or not str(victim.get("name", "")).startswith(AN.PREFIX):
        raise AN.Fail(f"an address-mode leg refuses the victim {victim.get('name')!r} at {ip}: loopback or not an {AN.PREFIX}* container")


def source_seconds(text: str, name: str) -> int:
    m = re.search(rf"const {name}: Duration = Duration::from_secs\(([0-9* ]+)\);", text)
    if not m:
        raise AN.Fail(f"{name} is not a plain `Duration::from_secs` constant in the node source")
    out = 1
    for f in m[1].split("*"):
        out *= int(f)
    return out


def gate_bound(consts: dict, numbers: dict, blocks: int) -> dict:
    """PURE. The bound of Story 20.10 for ONE dialled peer (`agc_sync_gate::dialled_grant_bound`), from the node's printed constants, then one tip answer and
    the node's ceiling for the blocks. WAITER_TTL is not printed: it is solved from the printed DIALLED_GRANT_BOUND (period + d x (turn + ttl) + ttl). The turn
    is a holder that delivers no whole block, as the tool's `junk_hold_bound(1 header)` states it."""
    period, bound, d, turn_max = (consts[f"AGC_SYNC_GATE_{k}"] for k in ("DIALLED_PERIOD_MS", "DIALLED_GRANT_BOUND_MS", "MAX_DIALLED_WAITERS", "MAX_TURN_MS"))
    ttl_ms, rest = divmod(bound - period - d * turn_max, d + 1)
    if rest or ttl_ms <= 0:
        raise AN.Fail(f"the printed DIALLED_GRANT_BOUND does not have the shape period + d x (turn + ttl) + ttl: {bound}")
    ttl = ttl_ms / 1000
    turn = numbers["SYNC_SLACK"] + numbers["PER_BLOCK_BUDGET"] * 2 + numbers["POLL_INTERVAL"] + (numbers["PER_BLOCK_BUDGET"] - 1)
    grant = period / 1000 + (turn + ttl) + ttl
    ceiling = numbers["PER_BLOCK_BUDGET"] * max(blocks, 1) + numbers["SYNC_SLACK"]
    return {"bound_s": grant + numbers["TIP_TIMEOUT"] + ceiling, "grant_bound_s": grant, "turn_assumed_s": turn, "waiter_ttl_s": ttl, "blocks": blocks,
            "stated_in": "node/applications/agc_node/src/agc_sync_gate.rs `dialled_grant_bound` (Story 20.10, spec-20-10 change log); printed by `agc_node --print-constants`"}


def honest_block_verdict(seconds: float | None, bound_s: float) -> dict:
    if seconds is None:
        return {"verdict": "fail", "reasons": [f"the honest block did not arrive within {bound_s:g} s"]}
    if seconds > bound_s:
        return {"verdict": "fail", "reasons": [f"the honest block took {seconds:.1f} s, over the bound {bound_s:g} s"]}
    return {"verdict": "pass", "reasons": [f"the honest block arrived in {seconds:.1f} s (bound {bound_s:g} s)"]}


def combine(*parts: dict) -> dict:
    """PURE. Any fail is a fail; else any invalid is invalid; else pass. Nothing to combine is invalid."""
    words = [p.get("verdict") for p in parts]
    word = "fail" if "fail" in words else "pass" if words and all(w == "pass" for w in words) else "invalid"
    return {"verdict": word, "reasons": [r for p in parts if p.get("verdict") == word for r in p.get("reasons", [])]}


def inside_limit_control(baseline: bool, lines: list[dict], probes: list[tuple[float, bool]], places: int, idle_s: float, release_by_s: float) -> dict:
    """PURE. The red control of a stream leg: the answer the judge got INSIDE the idle limit, put where the late probe goes, must read fail. If the judge cannot
    read red on the live readings, the leg proves nothing."""
    inside = [(at, ok) for at, ok in probes if at < idle_s]
    if not inside:
        return {"read_red": False, "reasons": ["no probe inside the idle limit"]}
    swapped = inside + [(idle_s + 1, inside[-1][1])]
    v = AT.stream_release_verdict(baseline, lines, swapped, places, idle_s, release_by_s)
    return {"read_red": v["verdict"] == "fail", "verdict": v["verdict"], "reasons": v["reasons"]}


def release_deadline(numbers: dict, drip: bool) -> float:
    """PURE. A never-read stream: only the idle limit may free it before the rate window and the client's deadline. A drip may also be cut by the rate floor."""
    if drip:
        return numbers["STREAM_RATE_WINDOW"] + numbers["STREAM_IDLE_LIMIT"]
    return min(numbers["STREAM_RATE_WINDOW"], CFG["rpc_client_deadline_s"])


def stream_leg_verdict(release: dict, block: dict, control: dict, red: dict, held_s: list[float], last_probe_s: float, probe_late_by_s: float) -> dict:
    """PURE. A stream leg's verdict. A failed no-attack control is a broken setup. A release not seen on probes that ran late (a slow block holds them back) is
    not a finding. Hostile streams that ended early void a pass, never a late block."""
    if control["verdict"] != "pass":
        return {"verdict": "invalid", "reasons": ["the honest control (no attack) failed: " + "; ".join(control["reasons"])]}
    if release["verdict"] != "pass" and probe_late_by_s > CFG["probe_slack_s"]:
        release = {"verdict": "invalid", "reasons": [f"a probe ran {probe_late_by_s:.1f} s late: the release was not observed on schedule"]}
    if block["verdict"] != "fail" and any(h < last_probe_s for h in held_s):
        return {"verdict": "invalid", "reasons": ["a hostile container did not hold its streams through the last probe"]}
    verdict = combine(release, block, control)
    if verdict["verdict"] == "pass" and not red["read_red"]:
        return {"verdict": "invalid", "reasons": ["the red control did not read red: " + "; ".join(red["reasons"])]}
    return verdict


def serve_view(report: dict) -> dict:
    """A `hostile_serve` / `push_squat` report as `push_squat.compare_control` reads one (`delivery`)."""
    return {"verdict": report.get("verdict"), "delivery": report.get("delivery") or report.get("honest_peer") or {}}


STATUS_FIELDS = {"tip": r"\bTip: (\d+|none)", "connections": r"\bConnections: (\d+\|\d+)", "peer_table": r"\bPeers: (in \d+ out \d+ addr \d+ ranges \d+ seen \d+ unseen \d+)",
                 "banned": r"\bBanned: (\d+)", "rpc_sessions": r"\bRpc: (\d+/\d+)", "drops": r"\bdrops: (.*?)(?=,? +Banned:| \S*Banned:|$)"}


def parse_status(text: str) -> dict:
    """PURE. The last status line the node wrote (Story 20.25's view): connections, the peer table's rows, bans, RPC sessions and the drop table."""
    lines = [ln for ln in text.splitlines() if "Connections:" in ln and "Tip:" in ln]
    if not lines:
        return {}
    ln = re.sub(r"\x1b\[[0-9;?]*[A-Za-z]", "", lines[-1])
    out = {}
    for key, pat in STATUS_FIELDS.items():
        m = re.search(pat, ln)
        if m:
            out[key] = m[1].strip(" |,")
    return out


def ban_lines(text: str) -> list[str]:
    """PURE. What the victim's own logs say it banned (the status line only counts), the last 10 lines. A zero count and "never banned" are not bans."""
    return [ln[:400] for ln in text.splitlines()
            if re.search(r"(?i)\bbann(ed|ing)\b", ln) and "Connections:" not in ln and not re.search(r"(?i)banned: 0\b|never banned", ln)][-10:]


def resources(samples: list[tuple[float, int, int, float]]) -> dict:
    """PURE. samples: (time, VmRSS kB, VmHWM kB, processor seconds). Start, end and peak; the processor figure is the process's own."""
    if len(samples) < 2:
        return {"error": f"only {len(samples)} sample(s): not measured"}
    rates = [(b[3] - a[3]) / (b[0] - a[0]) * 100 for a, b in zip(samples, samples[1:]) if b[0] > a[0]]
    return {"rss_kb_start": samples[0][1], "rss_kb_end": samples[-1][1], "rss_kb_peak_sampled": max(s[1] for s in samples), "vmhwm_kb": max(s[2] for s in samples),
            "cpu_s_start": round(samples[0][3], 2), "cpu_s_end": round(samples[-1][3], 2), "cpu_s_used": round(samples[-1][3] - samples[0][3], 2),
            "cpu_percent_of_one_core_peak": round(max(rates), 1) if rates else None, "window_s": round(samples[-1][0] - samples[0][0], 1), "samples": len(samples)}


def leftovers(containers: list[str], networks: list[str], tmux_sessions: list[str]) -> list[str]:
    """PURE. What of this matrix's is still running after a teardown (another project's objects are not ours to count)."""
    return AN.check_no_leftovers(containers, networks) + [f"tmux session {s} is left" for s in tmux_sessions if s == HS.SESSION]


# ---------------------------------------------------------------------------------------------------------------------------------------------
# Story 27.6: the one honest peer outside the containers
# ---------------------------------------------------------------------------------------------------------------------------------------------
# In the reason of a leg whose victim and honest peer never had a connection: the two-machine session stops on it.
NEVER_CONNECTED = "did not dial its honest peer: it never connected"
BOX_LINE = re.compile(r"sync\.no_work_box|claims read NotHeavier")
NOT_A_BAN = re.compile(r"(?i)not (be )?banned|never banned")


def external_peer(text: str) -> dict:
    """PURE. The honest peer's record as the leg uses one (`pk`, `v4`, `grpc`, `i`, as a node of the address network has). Its advertised port is the
    containers' p2p port, so that every reading of the victim's sockets holds; a loopback address is refused. `from`: the addresses its own calls may
    come from."""
    try:
        d = json.loads(text)
        out = {k: str(d[k]) for k in ("pk", "node_id", "v4", "grpc", "http")}
        gate = {k: str(v) for k, v in d["gate"].items()} if d.get("gate") else None
        ip = ipaddress.ip_address(out["v4"])
    except (ValueError, KeyError, TypeError, AttributeError) as e:
        raise AN.Fail(f"--honest-peer is not a peer record: {type(e).__name__}: {e}") from e
    if ip.is_loopback or ip.is_unspecified:
        raise AN.Fail(f"--honest-peer: {ip} is loopback or unspecified: the honest peer needs a real address")
    return {**out, "from": [out["v4"], *d.get("from", [])], "profile": d.get("profile"), "gate": gate, "i": 0, "name": "honest-peer", "external": True}


def takes_external_peer(r: dict) -> bool:
    return r["name"] == "gate-chain" or (r["network"] == "addr" and r.get("runner") in (None, "churn") and not r.get("setting"))


# What a `gate-chain` result says of its network when its honest peer is outside the containers: it is not the loopback leg.
EXTERNAL_GATE_NOTE = ("the honest peer has a real address outside the containers; the hostile identities share the target's network namespace and reach it on "
                      "127.0.0.1, so the node's address limits are exempt for them, as in the one-machine leg")


def publishable(text: str, peer_v4: str) -> str:
    """PURE. A result of a two-machine leg without the honest peer's address or this user's home path: the file may be published."""
    return re.sub(rf"(?<![0-9.]){re.escape(peer_v4)}(?![0-9])", "<honest>", text).replace(str(Path.home()), "~")


def honest_tip(honest: dict) -> dict | None:
    return AN.tip_at(honest["http"]) if honest.get("external") else AN.http_tip(honest["v4"])


def peer_standing(text: str, peer: dict) -> dict:
    """PURE. What the victim's own logs say of this one peer: the lines that name it, those that ban it, those that box it, and the drop table's count
    of boxes (of any peer)."""
    names = (peer["node_id"][:16], peer["pk"], f"/ip4/{peer['v4']}/")
    lines = [ln for ln in text.splitlines() if any(n in ln for n in names)]
    boxes = re.search(r"sync\.no_work_box=(\d+)", parse_status(text).get("drops", ""))
    return {"named_lines": len(lines), "ban_lines": ban_lines("\n".join(ln for ln in lines if not NOT_A_BAN.search(ln))),
            "box_lines": [ln[:400] for ln in lines if BOX_LINE.search(ln)][-10:], "no_work_box_drops": int(boxes[1]) if boxes else 0}


def standing_verdict(s: dict) -> dict:
    """PURE. An honest peer banned or boxed is a failure, whatever the block's time. A log that never names the peer says nothing."""
    bad = [f"the victim {word} the honest peer: {s[key][-1]}" for key, word in (("ban_lines", "banned"), ("box_lines", "boxed")) if s[key]]
    if bad:
        return {"verdict": "fail", "reasons": bad}
    if not s["named_lines"]:
        return {"verdict": "invalid", "reasons": ["the victim's logs never name the honest peer: its standing could not be read"]}
    if s["no_work_box_drops"]:
        return {"verdict": "invalid", "reasons": [f"the victim boxed {s['no_work_box_drops']} peer(s) and no log line says which"]}
    return {"verdict": "pass", "reasons": ["the honest peer was neither banned nor boxed"]}


# ---------------------------------------------------------------------------------------------------------------------------------------------
# measuring
# ---------------------------------------------------------------------------------------------------------------------------------------------
class Sampler:
    """Reads the victim every few seconds on a thread. `read()` returns (VmRSS kB, VmHWM kB, processor seconds) or None."""

    def __init__(self, read) -> None:
        self.read, self.samples, self.stop_flag = read, [], threading.Event()
        self.thread = threading.Thread(target=self._run, daemon=True)

    def one(self) -> None:
        try:
            got = self.read()
        except Exception:      # noqa: BLE001. A node that is restarting or gone gives no sample
            got = None
        if got:
            self.samples.append((time.monotonic(), *got))

    def _run(self) -> None:
        while not self.stop_flag.is_set():
            self.one()
            self.stop_flag.wait(CFG["sample_every_s"])

    def __enter__(self):
        self.thread.start()
        return self

    def __exit__(self, *_exc):
        self.stop_flag.set()
        self.thread.join(timeout=60)
        self.one()


def _status_kb(text: str, key: str) -> int:
    return int(re.search(rf"{key}:\s+(\d+) kB", text)[1])


def read_container(name: str):
    AN.refuse_foreign(name)
    r = AN.docker("exec", name, "sh", "-c", "cat /proc/1/status; cat /sys/fs/cgroup/cpu.stat", check=False, timeout=30)
    if r.returncode != 0:
        return None
    return _status_kb(r.stdout, "VmRSS"), _status_kb(r.stdout, "VmHWM"), int(re.search(r"usage_usec (\d+)", r.stdout)[1]) / 1e6


def read_target_process(node_dir: str):
    """The loopback target: the agc_node whose `-b` is `node_dir`."""
    for p in Path("/proc").glob("[0-9]*"):
        try:
            argv = (p / "cmdline").read_bytes().split(b"\0")
            if not argv[0].endswith(b"agc_node") or node_dir.encode() not in argv:
                continue
            status = (p / "status").read_text()
            f = (p / "stat").read_text().rsplit(")", 1)[1].split()
            return _status_kb(status, "VmRSS"), _status_kb(status, "VmHWM"), (int(f[11]) + int(f[12])) / os.sysconf("SC_CLK_TCK")
        except (OSError, IndexError, TypeError, ValueError):
            continue
    return None


# ---------------------------------------------------------------------------------------------------------------------------------------------
# the address network
# ---------------------------------------------------------------------------------------------------------------------------------------------
def victim_log_dir(victim: dict) -> Path:
    return Path(victim["dir"]) / "localnet" / "log" / "base_node"


def log_marks(victim: dict) -> dict:
    return {f.name: f.stat().st_size for f in victim_log_dir(victim).glob("*.log")}


def log_since(victim: dict, marks: dict) -> str:
    out = []
    for f in sorted(victim_log_dir(victim).glob("*.log")):
        with f.open("rb") as fh:
            at = marks.get(f.name, 0)
            fh.seek(at if f.stat().st_size >= at else 0)      # a rolled file is read whole
            out.append(fh.read().decode(errors="replace"))
    return "\n".join(out)


def stop_ours(name: str) -> None:
    AN.refuse_foreign(name)
    labels = AN.container_labels(name)
    if labels is None or not AN.is_ours(name, labels):
        raise AN.Fail(f"refusing to stop {name}: it is not ours")
    AN.docker("stop", "-t", "20", name, timeout=120)


def log_the_status_line(victim: dict) -> None:
    """The status line is written at INFO under `base_node::app::status`, which the default log configuration drops: route it to a file (this run's node only)."""
    cfg = Path(victim["dir"]) / "localnet" / "config" / "base_node" / "log4rs.yml"
    text = cfg.read_text()
    if "base_node::app::status" not in text:
        if "loggers:\n" not in text:
            raise AN.Fail(f"{cfg} has no loggers section")
        cfg.write_text(text.replace("loggers:\n", "loggers:\n  base_node::app::status:\n    level: info\n    appenders:\n      - other\n    additive: false\n", 1))


def outbound_ports(victim: dict, honest: dict) -> set[int]:
    """The victim's own ports of its connections to the honest node's listener."""
    return {lp for _lh, lp, ph, pp in AN.ss_of(victim["name"], established=True) if ph == honest["v4"] and pp == AN.PORTS["p2p"]}


def outbound_to(victim: dict, honest: dict) -> bool:
    return bool(outbound_ports(victim, honest))


def lasting_outbound(victim: dict, honest: dict) -> bool:
    """The victim dialled the honest node and the connection stays. A node that starts calls its seeds first and hangs up at once: that call is not it."""
    before = outbound_ports(victim, honest)
    if not before:
        return False
    time.sleep(CFG["dial_lasts_s"])
    return bool(before & outbound_ports(victim, honest))


def recreate_until_it_dials(victim: dict, honest: dict, extra: list[str]) -> int:
    """Recreate the victim until the connection to its one honest peer is one it DIALLED. The honest node calls back first when it still redials the
    victim it just lost, and then the victim never dials: the two are connected already. So the victim stays away longer each time, until the honest
    node's redials are far enough apart. Returns the number of tries.
    When a history is wanted (`hold_network.py`) the honest node mines while the victim is away, so that the victim has a sync to be served, and the victim
    then keeps the connection until it has saved the honest peer."""
    history_s = HN.history_wanted_s()
    t_start = time.monotonic()
    end = t_start + CFG["setup_wait_s"] * 2 + history_s
    honest_first, connected = 0, False
    for n in range(100):
        AN.rm_container(victim["name"])
        time.sleep(20 * n)
        if history_s:
            AN.mine(honest, CFG["history_blocks"])
        AN.run_node_container(victim, AN.node_args(victim, honest) + extra)
        while time.monotonic() < end:
            conns = AN.ss_of(victim["name"])
            connected = connected or outbound_to(victim, honest)      # also a connection that does not last
            if AN.http_tip(victim["v4"]) and lasting_outbound(victim, honest):
                connected = True
                if history_s:
                    saved = HN.wait_for_a_history(Path(victim["dir"]) / "localnet" / "data" / "base_node", history_s, still=lambda: outbound_to(victim, honest))
                    if not outbound_to(victim, honest):
                        break      # it lost the connection that earns the history: start again
                    if saved is None:
                        raise AN.Fail(f"the victim saved no anchor and proven peer within {history_s:.0f} s: there is no history to restart with")
                return n + 1
            if any(lp == AN.PORTS["p2p"] and ph in honest.get("from", (honest["v4"],)) for _lh, lp, ph, _pp in conns):
                honest_first += 1
                break      # the honest node was first
            time.sleep(1)
        else:
            break
    waited = f"waited {time.monotonic() - t_start:.0f} s, {n + 1} {'try' if n == 0 else 'tries'}"
    if honest_first:
        raise AN.Fail(f"the recreated victim did not dial its honest peer: the honest node dialled first in {honest_first} of them ({waited})")
    if connected:
        raise AN.Fail(f"the recreated victim did not dial its honest peer for long enough: its connection did not last ({waited})")
    raise AN.Fail(f"the recreated victim {NEVER_CONNECTED}, and the honest node never called it ({waited})")


def setup_one_honest_peer(setting: str | None, peer: dict | None = None) -> tuple[dict, dict, dict]:
    """The ten-container network, then: eight nodes stopped, a chain long enough that an unread header stream cannot be buffered away, and the victim
    recreated (with `setting` naming the honest peer) so that it DIALS its one honest peer. Returns (victim, honest, record). With `peer` (Story 27.6)
    the honest node is outside the containers: node 0 is stopped too, and the victim gets the chain only once it has dialled that peer."""
    if AN.cmd_up(argparse.Namespace(nodes=CFG["nodes"], force=False)) != 0:
        raise AN.Fail("the address network did not come up")
    rec = AN.read_record()
    honest, victim = peer or rec["node"][0], rec["node"][-1]
    require_address_victim(victim)
    others = [n["name"] for n in rec["node"][0 if peer else 1:-1]]
    with ThreadPoolExecutor(len(others)) as pool:      # at once: each takes its whole stop grace
        list(pool.map(stop_ours, others))
    AN.mine(honest, CFG["chain"])
    tip = honest_tip(honest)
    if not tip or (not peer and AN.wait_tip(victim, tip["hash"], CFG["setup_wait_s"]) is None):
        raise AN.Fail("the victim did not reach the honest node's chain before the leg")
    log_the_status_line(victim)
    extra = []
    if setting:
        extra = ["-p", f'base_node.{setting}=["{honest["pk"]}::/ip4/{honest["v4"]}/tcp/{AN.PORTS["p2p"]}"]']
    tries = recreate_until_it_dials(victim, honest, extra)
    if peer and AN.wait_tip(victim, tip["hash"], CFG["external_setup_wait_s"]) is None:
        raise AN.Fail("the victim did not reach the honest peer's chain before the leg")
    took = None
    if setting:
        needle = {"force_sync_peers": "force_sync_peers names", "pinned_peers": "Pinned peers: 1 named"}[setting]
        end = time.monotonic() + 30
        while took is None:
            took = next((ln[:300] for ln in log_since(victim, {}).splitlines() if needle in ln), None)
            if took is None:
                if time.monotonic() > end:
                    raise AN.Fail(f"the victim's log never says {needle!r}: the setting {setting} did not take effect")
                time.sleep(1)
    return victim, honest, {"nodes_up": CFG["nodes"], "stopped_for_one_honest_peer": others, "chain_height": CFG["chain"],
                            "setting": setting, "setting_took_effect": took, "victim_dialled_the_honest_peer": True, "tries_until_it_dialled": tries}


def mine_and_time(honest: dict, victim: dict, bound_s: float) -> float | None:
    t0 = time.monotonic()
    want = AN.mine(honest, CFG["stream_blocks"])[-1]["hash"]
    return None if AN.wait_tip(victim, want, bound_s) is None else round(time.monotonic() - t0, 2)


def stranger_probe(victim: dict) -> dict:
    return SD.probe(AN.honest_address(), victim)


def teardown() -> None:
    """The whole network, the hostile and probe containers included. A container still removing itself makes one pass fail: one more pass, then it raises."""
    HN.hold_network()
    try:
        AN.cmd_down(argparse.Namespace())
    except AN.Fail as e:
        AN.say(f"teardown, first pass: {e}")
        time.sleep(10)
        AN.cmd_down(argparse.Namespace())


def open_the_streams(victim: dict, period_s: int, hold_s: float, procs: list) -> list[dict]:
    """Starts the attackers of `addr_net.stream_attackers`, a wave once the one before it holds its streams. Adds each process to `procs`, for the caller to
    end, and returns what each printed."""
    opened = []
    for wave in AN.stream_attackers():
        started = []
        for h, streams in wave:
            sub = ["stream-drip", "--streams", str(streams), "--period-secs", str(period_s), "--hold-secs", str(hold_s)]
            started.append(subprocess.Popen(["docker", *AN.hostile_docker_args(h, h["name"]), *AN.tool_argv(victim, h, sub)], stdout=subprocess.PIPE,
                                            stderr=subprocess.DEVNULL, text=True))
            procs.append(started[-1])
        for p in started:
            line = AN.read_line(p, AN.PLAN["line_wait_s"])
            if not line.strip():
                raise AN.Fail("a hostile container printed no line")
            opened.append(AN.parse_tool_json(line))
    return opened


def run_stream_leg(r: dict, numbers: dict, consts: dict, peer: dict | None = None) -> dict:
    places = numbers["stranger_places"]
    idle = numbers["STREAM_IDLE_LIMIT"]
    drip = r["period"] == "drip"
    period = CFG["drip_period_s"] if drip else CFG["never_read_period_s"]
    release_by = release_deadline(numbers, drip)
    bound = gate_bound(consts, numbers, CFG["stream_blocks"])
    out: dict = {}
    procs: list = []
    # one network at a time: one that exists already is not this leg's to tear down
    existing = AN.check_no_leftovers(*AN.all_prefixed())
    if existing:
        raise AN.Fail("an address network (or its remains) exists already: " + "; ".join(existing))
    try:
        victim, honest, out["setup"] = setup_one_honest_peer(r.get("setting"), peer)
        with Sampler(lambda: read_container(victim["name"])) as sampler:
            control_s = mine_and_time(honest, victim, bound["bound_s"])
            baseline = stranger_probe(victim)
            marks = log_marks(victim)
            hold = (CFG["drip_last_probe_s"] if drip else CFG["probe_late_s"]) + CFG["after_probe_s"]
            opened = open_the_streams(victim, period, hold, procs)
            t0 = time.monotonic()
            probes: list[tuple[float, bool]] = []
            answers = []
            late_by = [0.0]

            def probe_at(at: float) -> bool:
                time.sleep(max(0.0, t0 + at - time.monotonic()))
                real = round(time.monotonic() - t0, 1)
                late_by.append(real - at)
                p = stranger_probe(victim)
                if str(p.get("error", "")).startswith("tool "):      # the probe broke: that is not the node refusing
                    raise AN.Fail(f"the stranger probe at {real} s broke: {p['error']}")
                probes.append((real, SD.probe_ok(p)))
                answers.append({"at_s": real, **p})
                AN.say(f"  {r['name']}: probe at {real} s: {'served' if SD.probe_ok(p) else 'refused'}")
                return SD.probe_ok(p)

            probe_at(CFG["probe_early_s"])
            under_s = mine_and_time(honest, victim, bound["bound_s"])
            AN.say(f"  {r['name']}: honest block {control_s} s with no attack, {under_s} s under it (bound {bound['bound_s']:g} s)")
            probe_at(CFG["probe_mid_s"])
            if not probe_at(CFG["probe_late_s"]) and drip:
                probe_at(CFG["drip_last_probe_s"])
            done = []
            for p in procs:
                line = AN.read_line(p, hold + 60)
                done.append(AN.parse_tool_json(line) if line.strip() else {})
            server = AT.parse_serve_spent(log_since(victim, marks))
            status = parse_status(log_since(victim, marks))
            bans = ban_lines(log_since(victim, {}))
            standing = peer_standing(log_since(victim, {}), honest) if peer else None
        out["resources"] = resources(sampler.samples)
    finally:
        for p in procs:
            try:
                p.wait(timeout=30)      # a hostile container that ends on its own removes itself (`--rm`): let it, before the teardown looks
            except subprocess.TimeoutExpired:
                p.kill()
        teardown()
    release = AT.stream_release_verdict(SD.probe_ok(baseline), server, probes, places, idle, release_by)
    block = honest_block_verdict(under_s, bound["bound_s"])
    control = honest_block_verdict(control_s, bound["bound_s"])
    red = inside_limit_control(SD.probe_ok(baseline), server, probes, places, idle, release_by)
    verdict = stream_leg_verdict(release, block, control, red, [d.get("held_s", 0) for d in done], probes[-1][0], max(late_by))
    if standing:
        verdict = combine(verdict, standing_verdict(standing))
        out["honest_peer_standing"] = standing
    out.update({"honest_control": {"baseline_probe": baseline, "block_s_no_attack": control_s}, "red_control": red,
                "honest_block": {"seconds": under_s, "control_seconds": control_s, **bound},
                "streams": {"asked": r["hostile_ids"], "client_said_opened": sum(o.get("streams_opened", 0) for o in opened), "stranger_places": places,
                            "period_s": period, "server_lines": server, "probes": answers, "release": release, "hostile_reports": done},
                "tables": {"status_line": status, "server_streams_open_at_refusal": [x["streams_open"] for x in server]}, "victim_ban_lines": bans, **verdict})
    return out


# ---------------------------------------------------------------------------------------------------------------------------------------------
# the loopback legs
# ---------------------------------------------------------------------------------------------------------------------------------------------
def loopback_command(r: dict, control: bool, out: Path) -> list[str]:
    if r["name"] == "push-squat":
        return [sys.executable, str(HERE / "push_squat.py"), "--variant", "control" if control else "defended", "--ids", str(r["hostile_ids"]), "--out", str(out)]
    ids = [] if r.get("ids_fixed") else ["--ids", str(r["hostile_ids"])]
    return [sys.executable, str(HERE / "hostile_serve.py"), "--leg", r["name"], *ids, *(["--honest-dials"] if control else []), "--out", str(out)]


def loopback_down() -> None:
    """A tool that was killed never reached its own teardown."""
    subprocess.run([str(HERE / "down.sh"), "--quiet"], check=False, env={**os.environ, "AGC_TESTNET_RUN": str(HS.RUN), "AGC_TESTNET_SESSION": HS.SESSION})


def run_loopback_once(r: dict, control: bool) -> dict:
    variant = "red-control" if control else "run"
    SCRATCH.mkdir(parents=True, exist_ok=True)
    raw = SCRATCH / f"{r['name']}-{variant}.json"
    raw.unlink(missing_ok=True)
    pane = HS.RUN / "logs" / "node0.pane.log"
    pane.unlink(missing_ok=True)      # an earlier leg's status line is not this victim's
    argv = loopback_command(r, control, raw)
    status: dict = {}
    with Sampler(lambda: read_target_process(str(HS.node_dir(HS.TARGET)))) as sampler:
        p = subprocess.Popen(argv)
        try:
            end = time.monotonic() + CFG["loopback_timeout_s"]
            while p.poll() is None:
                if time.monotonic() > end:
                    raise AN.Fail(f"{r['name']} ({variant}) did not end within {CFG['loopback_timeout_s']} s")
                if pane.exists():
                    status = parse_status(pane.read_text(errors="replace")) or status
                time.sleep(2)
        finally:
            if p.poll() is None:
                p.kill()
                p.wait(timeout=30)
                loopback_down()
    if not raw.exists():
        raise AN.Fail(f"{r['name']} ({variant}) wrote no result (exit {p.returncode})")
    doc = json.loads(raw.read_text())
    report = doc.get("run") or doc.get("report") or {}
    return {"command": [Path(argv[1]).name, *argv[2:-2]], "exit": p.returncode, "report": report, "leg_error": doc.get("leg_error") or report.get("leg_error"),
            "honest_link": doc.get("honest_link") or report.get("honest_link"), "target_dialled_hostile": doc.get("hostile_ids_the_target_dialled"),
            "resources": resources(sampler.samples), "status_line": status}


def control_effect(run_report: dict, red_report: dict) -> dict:
    """PURE. `push_squat.compare_control`'s word (shown, not_shown, invalid) for any serving leg, with reasons that name the honest peer's two times and not one script."""
    a, b = serve_view(run_report), serve_view(red_report)
    if "delivered_s" not in b["delivery"]:
        return {"effect": "invalid", "reasons": ["the red control measured no delivery"]}
    effect = PS.compare_control(a, b)
    times = f"chosen peer {a['delivery'].get('delivered_s')} s, stranger {b['delivery'].get('delivered_s')} s (None: not delivered within the bound)"
    if "ratio" in effect:
        times += f", {effect['ratio']}x against a factor of 2.0"
    return {**{k: v for k, v in effect.items() if k != "reasons"}, "reasons": [times] if effect["effect"] != "invalid" else effect["reasons"]}


def judge_loopback(run: dict, red: dict, alone_s: float | None, bound: dict) -> dict:
    """PURE. The leg's verdict from the attack run, the red control (the honest peer a stranger) and the honest control (no attacker). A pass needs the tool's
    pass, the block within the bound, an honest control and a red control that READ red: without that last, nothing shows the leg could have failed."""
    delivery = serve_view(run["report"])["delivery"]
    word = run["report"].get("verdict") or "invalid"
    tool = {"verdict": word, "reasons": run["report"].get("reasons") or [run.get("leg_error") or f"the tool's verdict: {word}"]}
    effect = control_effect(run["report"], red["report"]) if red["report"] else {"effect": "invalid", "reasons": [red.get("leg_error") or "no report"]}
    verdict = tool if word == "invalid" else combine(tool, honest_block_verdict(delivery.get("delivered_s"), bound["bound_s"]))
    if alone_s is None or alone_s > bound["bound_s"]:      # as for the stream legs: a broken setup is not a finding against the node
        verdict = {"verdict": "invalid", "reasons": [f"no honest control: the block's time with no attacker was not measured inside the bound ({alone_s} s)"]}
    elif verdict["verdict"] == "pass" and effect["effect"] != "shown":
        verdict = {"verdict": "invalid", "reasons": [f"the red control did not read red ({effect['effect']}: {'; '.join(effect['reasons'])}): the block arrived in time, "
                                                     "but nothing shows this leg could have failed"]}
    red_s = serve_view(red["report"])["delivery"].get("delivered_s")
    return {"honest_control": {"run": "the same network, no hostile peer (`hostile_serve.py --leg honest-alone`)", "delivered_s": alone_s},
            "red_control": {"effect": effect, "delivered_s": red_s, "read_red": effect["effect"] == "shown"},
            "honest_block": {"seconds": delivery.get("delivered_s"), "control_seconds": alone_s, "stranger_seconds": red_s,
                             "tool_bound_s": delivery.get("bound_s"), "tool_bound_from": run["report"].get("bound_from"), **bound},
            "tool_verdict": word, "resources": run["resources"], "tables": {"status_line": run["status_line"]}, **verdict}


def honest_alone() -> dict:
    """The honest control of the serving legs, one run shared by them (they build the same network): kept in the results directory, and run again when
    it delivered nothing or was made with another node or tool binary."""
    kept = RESULTS / "honest-alone-loopback.json"
    old = json.loads(kept.read_text()) if kept.exists() else {}
    current = (((old.get("report") or {}).get("delivery") or {}).get("delivered_s") is not None
               and old.get("agc_node_sha256") == HS.sha256(AN.BIN / "agc_node") and old.get("tool_sha256") == HS.sha256(AN.EX / "agc_hostile_peer"))
    if not current:
        RESULTS.mkdir(parents=True, exist_ok=True)
        kept.unlink(missing_ok=True)
        try:
            subprocess.run([sys.executable, str(HERE / "hostile_serve.py"), "--leg", "honest-alone", "--out", str(kept)], check=False, timeout=CFG["loopback_timeout_s"])
        except subprocess.TimeoutExpired:
            loopback_down()
            raise
    return json.loads(kept.read_text()) if kept.exists() else {}


def run_loopback_leg(r: dict, numbers: dict, consts: dict) -> dict:
    alone = ((honest_alone().get("report") or {}).get("delivery") or {}).get("delivered_s")
    run = run_loopback_once(r, False)
    try:
        red = run_loopback_once(r, True)
    except Exception as e:      # noqa: BLE001. A measured red against the node is not lost to a broken control run; anything else stays NOT RUN
        if run["report"].get("verdict") != "fail":
            raise
        red = {"report": {}, "leg_error": f"{type(e).__name__}: {e}"[:600]}
    out = {**judge_loopback(run, red, alone, gate_bound(consts, numbers, CFG["gate_blocks"])), "run": run, "red_control_run": red}
    sessions = subprocess.run(["tmux", "ls", "-F", "#{session_name}"], capture_output=True, text=True, check=False).stdout.split()
    left = leftovers([], [], sessions)
    if left:
        AN.say(f"  {r['name']}: " + "; ".join(left))
        loopback_down()
        out["leftovers_found"] = left
    return out


# ---------------------------------------------------------------------------------------------------------------------------------------------
def node_numbers() -> dict:
    gate, poll, slots = (SOURCES[k].read_text() for k in ("gate", "poll", "slots"))
    out = {n: source_seconds(gate, n) for n in ("SYNC_SLACK", "PER_BLOCK_BUDGET")}
    out.update({n: source_seconds(poll, n) for n in ("TIP_TIMEOUT", "POLL_INTERVAL")})
    out["STREAM_IDLE_LIMIT"] = source_seconds(slots, "STREAM_IDLE_LIMIT")
    out["STREAM_RATE_WINDOW"] = source_seconds(slots, "STREAM_RATE_WINDOW")
    cut = re.search(r"pub const STREAM_CUT_WAIT: Duration = Duration::from_secs\((\d+) \* STREAM_RATE_WINDOW\.as_secs\(\)\);", slots)
    if not cut:
        raise AN.Fail("the node's wait after a cut stream is no longer written as this tool reads it")
    out["STREAM_CUT_WAIT"] = int(cut[1]) * out["STREAM_RATE_WINDOW"]
    total = re.search(r"pub const MAX_CONCURRENT_STREAMS: usize = (\d+);", slots)
    share = re.search(r"pub const RESERVED_CHOSEN_STREAMS: usize = MAX_CONCURRENT_STREAMS / (\d+);", slots)
    if not total or not share:
        raise AN.Fail("the node's stream places are no longer written as this tool reads them")
    out["stranger_places"] = int(total[1]) - int(total[1]) // int(share[1])
    return out


def run_leg(name: str, peer: dict | None = None, results: Path | None = None) -> int:
    r = row(name)
    results = results or RESULTS
    result = {"leg": name, "story": r.get("story", "20.22a"), **{k: r[k] for k in ("network", "network_note", "hostile_ids", "hostile_addresses")},
              "judge": r["verdict"], "red_control_is": r["red_control"], "honest_control_is": r["honest_control"], "started": time.strftime("%Y-%m-%d %H:%M:%S %z"),
              "repo_head": HS.git("rev-parse", "HEAD"), "scope": "one machine, one operator: not propagation, not independence. [CANDIDATE]"}
    if peer:
        result.update({"honest_peer": {k: peer[k] for k in ("pk", "node_id", "profile")}, "scope": "one operator; the honest peer is outside the containers, the victim and attackers are not. [CANDIDATE]"})
    for key in ("ids_fixed", "not_covered", "one_address_because", "ids_note"):
        if r.get(key):
            result[key] = r[key]
    try:
        for f in (AN.BIN / "agc_node", AN.BIN / "agc_miner", AN.EX / "agc_hostile_peer"):
            if not f.exists():
                raise AN.Fail(f"{f} is missing: build it (cd node && cargo build --release --no-default-features -p agc_node --bins --example agc_hostile_peer)")
            result.setdefault("sha256", {})[f.name] = HS.sha256(f)
        numbers = node_numbers()
        consts = LV.node_constants(AN.BIN / "agc_node")
        if peer and not takes_external_peer(r):
            raise AN.Fail(f"the leg {name} has no honest-peer mode")
        if peer and r["name"] == "gate-chain":
            import gate_chain_external      # Story 27.6; imported here, as it imports this module
            runner = gate_chain_external.run
            result.update({"network": "addr", "network_note": EXTERNAL_GATE_NOTE, "red_control_is": r["red_control"]})
        elif r.get("runner"):
            import connection_legs      # Story 20.22b; imported here, as it imports this module
            runner = connection_legs.run
        else:
            runner = run_stream_leg if r["network"] == "addr" else run_loopback_leg
        result.update(runner(r, numbers, consts, *([peer] if peer else [])))
    except Exception as e:      # noqa: BLE001. A leg that broke is NOT RUN, never passed
        result.update({"verdict": "not_run", "reasons": [f"{type(e).__name__}: {e}"[:600]]})
    results.mkdir(parents=True, exist_ok=True)
    target = results / r["result"]
    if result["verdict"] == "not_run" and target.exists():      # a leg that broke does not erase an earlier measurement
        target = target.with_suffix(".not-run.json")
    else:
        (results / r["result"]).with_suffix(".not-run.json").unlink(missing_ok=True)      # superseded by this run
    text = json.dumps(result, indent=1, default=str) + "\n"
    target.write_text(publishable(text, peer["v4"]) if peer else text)
    AN.say(f"{name}: {result['verdict']}: {result.get('reasons')}")
    return {"pass": 0, "fail": 1}.get(result["verdict"], 2)


def _cell(v) -> str:
    if isinstance(v, float):
        v = round(v, 2)
    return "-" if v is None or v == "" else str(v).replace("|", "/")


def summary_lines(results: dict) -> list[str]:
    """PURE. The markdown table of `results` ({leg: result or None}). A leg with no result file reads NOT RUN, never passed."""
    out = ["| leg | network | N ids / addresses | honest control (s) | red control | honest block (s) / 20.10 bound (s) | RSS peak / end (MB) | CPU used (s) / peak (% core) | tables (victim) | verdict |",
           "|---|---|---|---|---|---|---|---|---|---|"]
    for r in TABLE:
        d = results.get(r["name"])
        net = "addr" if r["network"] == "addr" else EXEMPT
        if not d or d.get("verdict") == "not_run":
            out.append(f"| {r['name']} | {net} | {r['hostile_ids']} / {r['hostile_addresses']} | - | - | - | - | - | - | NOT RUN |")
            continue
        res, hb = d.get("resources") or {}, d.get("honest_block") or {}
        control = (d.get("honest_control") or {}).get("block_s_no_attack", (d.get("honest_control") or {}).get("delivered_s"))
        red = d.get("red_control") or {}
        red_text = "judge check only" if r["red_control"] == _INSIDE and red.get("read_red") else "read red" if red.get("read_red") else "did NOT read red (" + (red.get("effect") or {}).get("effect", red.get("verdict", "?")) + ")"
        mem = f"{res['rss_kb_peak_sampled'] // 1024} / {res['rss_kb_end'] // 1024}" if "rss_kb_end" in res else "-"
        cpu = f"{res['cpu_s_used']} / {res['cpu_percent_of_one_core_peak']}" if "cpu_s_used" in res else "-"
        st = (d.get("tables") or {}).get("status_line") or {}
        tables = "; ".join(f"{k} {v}" for k, v in st.items() if k in ("connections", "peer_table", "banned", "rpc_sessions", "drops"))
        word = d["verdict"] + (" (a LATER run did not run)" if d.get("later_not_run") else "")
        out.append(f"| {r['name']} | {net} | {r['hostile_ids']} / {r['hostile_addresses']} | {_cell(control)} | {red_text} | {_cell(hb.get('seconds'))} / {_cell(hb.get('bound_s'))} "
                   f"| {mem} | {cpu} | {_cell(tables)} | {word} |")
    return out


def main() -> int:
    ap = argparse.ArgumentParser(description=__doc__, formatter_class=argparse.RawDescriptionHelpFormatter)
    g = ap.add_mutually_exclusive_group(required=True)
    g.add_argument("--leg", action="append", choices=list(AT.ATTACK_MATRIX_TIER))
    g.add_argument("--all", action="store_true")
    g.add_argument("--list", action="store_true")
    g.add_argument("--summary", action="store_true")
    ap.add_argument("--honest-peer", metavar="JSON", help="Story 27.6: the one honest peer is this node outside the containers; needs --out")
    ap.add_argument("--out", type=Path, help="the directory the result goes to (default testnet/results/story-20-22)")
    a = ap.parse_args()
    bad = table_problems()
    if bad:
        print("attack_matrix: " + "; ".join(bad), file=sys.stderr)
        return 2
    if a.list:
        for r in TABLE:
            print(json.dumps(r))
        return 0
    if a.summary:
        found = {r["name"]: json.loads(f.read_text()) for r in TABLE if (f := RESULTS / r["result"]).exists()}
        for name, doc in found.items():
            doc["later_not_run"] = (RESULTS / row(name)["result"]).with_suffix(".not-run.json").exists()
        print("\n".join(summary_lines(found)))
        return 0
    peer = None
    if a.honest_peer:
        if not a.out or not a.leg:
            ap.error("--honest-peer needs --leg and --out: it must not overwrite the one-machine results")
        try:
            peer = external_peer(a.honest_peer)
        except AN.Fail as e:
            ap.error(str(e))
        for sig in (signal.SIGTERM, signal.SIGINT):      # the session stops a leg with a signal: the leg's own teardown must still run
            signal.signal(sig, signal.default_int_handler)
    codes = [run_leg(name, peer, a.out) for name in (AT.ATTACK_MATRIX_TIER if a.all else a.leg)]
    return 1 if 1 in codes else max(codes)


if __name__ == "__main__":
    sys.modules.setdefault("attack_matrix", sys.modules["__main__"])
    sys.exit(main())
