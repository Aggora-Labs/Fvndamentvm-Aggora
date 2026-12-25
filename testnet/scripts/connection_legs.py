#!/usr/bin/env python3
"""Story 20.22b (D-834): THE CONNECTION LEGS of the attack matrix. Not a runner of its own: its rows are in `attack_matrix.TABLE`, which runs them
(`attack_matrix.py --leg listener-32`) and writes their results beside Story 20.22a's.

ADDRESS MODE ONLY (Story 20.7's containers). Node 0 is the one honest peer the victim (node 9) dialled. The NEWCOMERS (nodes 1 to 3, stopped, then given a
fresh identity and an empty chain) are honest nodes that talk to the victim ALONE (`connect_only`), so what one gets, it got from the victim.

  listener-slow-one-address  raw sockets that never speak, reopened as the node closes them, from ONE address
  listener-slow-fleet        the same from 30 addresses, one per /24
  listener-32                40 real identities, one connection each, from ONE address (the established-connection cap of 32 an address)
  listener-500               33 identities from each of 16 addresses in 8 /24 ranges (the total cap of 500)
  identity-churn             Story 20.9's churn (`identity_churn.one_run`), from 3 addresses, compressed
  serve-drain                16 unread header streams from 4 addresses, then a CHOSEN newcomer (the victim pins it) and a STRANGER newcomer

Every verdict is a pure function of the readings (tested on fabricated ones). `[CANDIDATE]`; nothing clears I-9.
"""
from __future__ import annotations

import argparse
import contextlib
import json
import re
import shutil
import statistics
import subprocess
import sys
import threading
import time
from collections import Counter
from concurrent.futures import ThreadPoolExecutor
from pathlib import Path

HERE = Path(__file__).resolve().parent
sys.path.insert(0, str(HERE))
import addr_net as AN  # noqa: E402
import agc_attack as AT  # noqa: E402
import attack_matrix as M  # noqa: E402
import identity_churn as IC  # noqa: E402
import stream_drip as SD  # noqa: E402

# Numbers live in dicts (test_liveness.Guard). The node's own limits are read from its source (`listener_numbers`), not typed here.
CFG = {"small_chain": 60, "drain_chain": 1500, "sockets": 40, "reopen_pause_s": 0.5, "raw_hold_s": 330, "established_hold_s": 330, "armed_wait_s": 420,
       "established_ids": 40, "total_ids_per_address": 33, "total_addresses": 16, "per_24": 2, "fleet": 30, "honest_probes": 3, "newcomer_timeout_s": 200, "stranger_timeout_s": 360,
       "control_runs": 3, "chosen_factor": 2.0, "chosen_slack_s": 5.0, "drain_hold_s": 130, "late_probe_s": 75, "early_probe_s": 2,
       "churn_minutes": 4.0, "churn_control_minutes": 1.5, "churn_addresses": 3, "settle_s": 10}

LISTENER_SOURCE = M.REPO / "node" / "comms" / "core" / "src" / "connection_manager" / "listener.rs"
MANAGER_SOURCE = M.REPO / "node" / "comms" / "core" / "src" / "connection_manager" / "manager.rs"
P2P_SOURCE = M.REPO / "node" / "base_layer" / "p2p" / "src" / "config.rs"

# A socket that connects and says nothing; the node closes it, and it is opened again after a pause, for `hold` seconds.
SLOW_PROBE = r"""
import socket, sys, time, json, selectors
host, port, n, hold, pause = sys.argv[1], int(sys.argv[2]), int(sys.argv[3]), float(sys.argv[4]), float(sys.argv[5])
socks = [None] * n
again = [0.0] * n
opened = closed = failed = 0
end = time.time() + hold
armed = False
while time.time() < end:
    now = time.time()
    for i in range(n):
        if socks[i] is None and now >= again[i]:
            s = socket.socket(socket.AF_INET, socket.SOCK_STREAM)
            s.settimeout(1)
            try:
                s.connect((host, port)); s.setblocking(False); socks[i] = s; opened += 1
            except OSError:
                failed += 1; again[i] = now + pause; s.close()
    for i in range(n):
        s = socks[i]
        if s is None:
            continue
        try:
            if s.recv(1) == b"":
                raise OSError("closed")
        except BlockingIOError:
            pass
        except OSError:
            s.close(); socks[i] = None; closed += 1; again[i] = time.time() + pause
    if not armed:
        armed = True
        print(json.dumps({"phase": "armed", "sockets": n}), flush=True)
    time.sleep(0.05)
print(json.dumps({"phase": "done", "opened": opened, "closed_by_node": closed, "connect_failed": failed, "open_at_end": sum(s is not None for s in socks)}), flush=True)
"""


# ---------------------------------------------------------------------------------------------------------------------------------------------
# pure parts
# ---------------------------------------------------------------------------------------------------------------------------------------------
def spread_addresses(n: int, per_24: int = 1) -> list[dict]:
    """`n` hostile addresses, `per_24` in each /24 of the hostile /16 (`addr_net.hostile_addresses` puts all in ONE /24, where the range cap of
    Story 20.18 stops them together)."""
    out = []
    for j in range(n):
        v4 = f"10.{240 + AN.PLAN['hostile_range']}.{j // per_24}.{AN.PLAN['hostile_host_base'] + j % per_24}"
        v6 = f"fd20:{0x7a00 + AN.PLAN['hostile_v6_range']:x}::{0x100 + j:x}"
        out.append({"j": j, "name": f"{AN.PREFIX}hostile{j}", "v4": v4, "v6": v6, "v4_range": AN.v4_range_of(v4), "v6_range": AN.v6_range_of(v6)})
    return out


REFUSAL_LINE = re.compile(r"^(\d{4}-\d\d-\d\d \d\d:\d\d:\d\d)\S* .*Refusing inbound connection from '/ip4/([0-9.]+)/tcp/\d+' before the handshake \((\w+)\)", re.M)


def refusals(text: str, since: str, sources: set[str] | None = None) -> dict:
    """The node's own count: one `debug!` line a refused socket (listener.rs `record_refusal`), by the guard's name, from `since` ("Y-m-d H:M:S")
    on, from `sources` (all when None)."""
    return dict(Counter(why for at, ip, why in REFUSAL_LINE.findall(text) if at >= since and (sources is None or ip in sources)))


def inbound_from(conns: list[tuple], p2p_port: int, sources: set[str]) -> Counter:
    """Established inbound connections of the victim (its local port is the p2p port), by source address."""
    return Counter(ph for _lh, lp, ph, _pp in conns if lp == p2p_port and ph in sources)


def newcomer_after_up(n: dict) -> float | None:
    """Seconds from the newcomer's own HTTP port opening to its first block: its start-up is not the victim's service."""
    if n.get("first_block_s") is None or n.get("http_up_s") is None:
        return None
    return round(n["first_block_s"] - n["http_up_s"], 2)


def chosen_threshold(control: list[dict]) -> float | None:
    """The chosen peer is "served at its control median": at most twice the median of the no-attack runs, plus a fixed slack. Fixed before any run."""
    times = [t for t in (newcomer_after_up(c) for c in control) if t is not None]
    if not times or len(times) < len(control):
        return None
    return round(CFG["chosen_factor"] * statistics.median(times) + CFG["chosen_slack_s"], 2)


def listener_leg_verdict(readings: dict) -> dict:
    """PURE. readings: expected_guards, refusals (hostile sources), peak_per_address, peak_total, cap_per_address and cap_total (None for raw sockets:
    the victim's `ss` also counts sockets still in the kernel's accept queue, so it is not what the node admitted: DW-1488), red_probe_served,
    newcomer, control, block, block_control, probes_served (honest probes served from another address).
    invalid: a newcomer never started, or a control failed, or an attacking container had ended before the newcomer was measured (`attack_still_running`: the first fleet run let
    the newcomer in only after the attack was over and read "pass"), or the guard this leg is about never bit, or the newcomer did not come in through
    the listener. fail: a cap was
    exceeded, or the honest newcomer did not sync, or the block was late. pass: otherwise, AND the red control read red (the same probe from an
    attacking address was refused). A newcomer that did not sync, or probes all refused, is the node's fault only if an expected guard bit and the
    red control read red; otherwise invalid. A pass has NO delay threshold: a newcomer that synced late within its wait passes."""
    c, n = readings["control"], readings["newcomer"]
    if n.get("http_up_s") is None:
        return {"verdict": "invalid", "reasons": ["the newcomer never started: nothing was measured"]}
    if c.get("synced_s") is None:
        return {"verdict": "invalid", "reasons": ["the honest control failed: the newcomer did not sync with no attack"]}
    if readings["block_control"]["verdict"] != "pass":
        return {"verdict": "invalid", "reasons": ["the honest control failed: " + "; ".join(readings["block_control"]["reasons"])]}
    if not readings["attack_still_running"]:
        return {"verdict": "invalid", "reasons": ["an attacking container had ended before the newcomer was measured: the newcomer was not measured under the attack"]}
    fail = []
    cap, total = readings.get("cap_per_address"), readings.get("cap_total")
    if cap is not None and readings["peak_per_address"] > cap:
        fail.append(f"one address held {readings['peak_per_address']} inbound connections, over the cap {cap}")
    if total is not None and readings["peak_total"] > total:
        fail.append(f"{readings['peak_total']} inbound connections were held, over the total cap {readings['cap_total']}")
    if readings["block"]["verdict"] == "fail":
        fail += readings["block"]["reasons"]
    shut_out = []
    if n.get("synced_s") is None:
        shut_out.append(f"an honest newcomer on another address did not sync from the victim within {CFG['newcomer_timeout_s']} s under the attack")
    if readings["probes_served"] == 0:
        shut_out.append("no honest stream probe from another address was served under the attack")
    bit = {g: readings["refusals"].get(g, 0) for g in readings["expected_guards"]}
    if fail or (shut_out and any(bit.values()) and readings["red_probe_served"] is False):
        return {"verdict": "fail", "reasons": fail + shut_out}
    if not any(bit.values()):
        return {"verdict": "invalid", "reasons": [f"none of {list(bit)} refused a hostile socket: the attack did not reach the guard (refusals {readings['refusals']})"]}
    if shut_out:
        return {"verdict": "invalid", "reasons": shut_out + ["but the red control did not read red, so the attack is not shown to be the cause"]}
    if n.get("inbound_at_victim") is not True:
        return {"verdict": "invalid", "reasons": ["the newcomer's connection was not seen inbound at the victim: its sync says nothing of the listener"]}
    if readings["red_probe_served"] is not False:
        return {"verdict": "invalid", "reasons": ["the red control did not read red: the probe from an attacking address was not refused"]}
    return {"verdict": "pass", "reasons": [f"guard(s) that refused the attacker: {bit}; the newcomer synced in {n['synced_s']} s (no attack: {c['synced_s']} s)"]}


def drain_leg_verdict(control: list[dict], chosen: dict, stranger: dict, lines_chosen: list[dict], lines_stranger: list[dict], stranger_places: int,
                      probes: list[tuple[float, bool]], block: dict, block_control: dict, stranger_probes: list[tuple[float, bool]] | None = None) -> dict:
    """PURE. The chosen newcomer must be served at its control median while the strangers' places are taken; the STRANGER newcomer is the red
    control (it must be held back) and is "refused only while spent": its first block comes by the time the places were seen free in ITS OWN drain
    (`stranger_probes`, all `probes` when None: the first late probe served, or `drain_hold_s` when the hostiles had left, whichever is sooner)
    plus the chosen threshold; a fresh stranger probe is refused
    early and served late. The newcomer's time is counted from its own HTTP port, a few seconds after the drain began, so the bound is lenient by
    that much."""
    threshold = chosen_threshold(control)
    if threshold is None or block_control["verdict"] != "pass":
        return {"verdict": "invalid", "reasons": ["the honest control (no attack) failed"], "threshold_s": threshold}
    if chosen.get("http_up_s") is None or stranger.get("http_up_s") is None:
        return {"verdict": "invalid", "reasons": ["a newcomer never started: nothing was measured"], "threshold_s": threshold}
    invalid = []
    for who, lines in (("chosen", lines_chosen), ("stranger", lines_stranger)):
        full = [x for x in lines if x["why"] == "streams full" and x["streams_open"] >= stranger_places and x["bytes_left"] > 0]
        if not full:
            invalid.append(f"{who} round: the node never said its {stranger_places} stranger places were taken")
    early = [ok for at, ok in probes if at < CFG["late_probe_s"]]
    late = [ok for at, ok in probes if at >= CFG["late_probe_s"]]
    if not early or any(early):
        invalid.append("a fresh stranger was not refused early in the drain")
    fail = []
    chosen_s, stranger_s = newcomer_after_up(chosen), newcomer_after_up(stranger)
    if chosen_s is None or chosen_s > threshold:
        fail.append(f"the CHOSEN newcomer's first block took {chosen_s} s, over {threshold} s")
    if chosen.get("synced_s") is None:
        fail.append("the CHOSEN newcomer did not reach the victim's tip within its wait")
    if block["verdict"] == "fail":
        fail += block["reasons"]
    if not late or not all(late):
        fail.append("a fresh stranger probe was still refused after the places should have been free")
    own = probes if stranger_probes is None else stranger_probes      # the other round's drain says nothing of when this one's places were free
    seen_free = min([at for at, ok in own if ok and at >= CFG["late_probe_s"]] + [CFG["drain_hold_s"]])
    free_by = round(seen_free + threshold, 2)
    if stranger_s is None:
        fail.append(f"the STRANGER newcomer got no block at all in its wait, though the places were free by {seen_free} s")
    elif stranger_s > free_by:
        fail.append(f"the STRANGER newcomer's first block took {stranger_s} s: held back longer than the places were seen taken ({free_by} s with the threshold)")
    out = {"threshold_s": threshold, "chosen_first_block_s": chosen_s, "stranger_first_block_s": stranger_s}
    if invalid:
        return {**out, "verdict": "invalid", "reasons": invalid}
    if fail:
        return {**out, "verdict": "fail", "reasons": fail}
    if stranger_s <= threshold:
        return {**out, "verdict": "invalid", "reasons": [f"the red control did not read red: the stranger was served in {stranger_s} s, within {threshold} s"]}
    return {**out, "verdict": "pass", "reasons": [f"chosen {chosen_s} s, stranger {stranger_s} s, threshold {threshold} s"]}


def outbound_verdict(samples: list[tuple[float, bool]], churn_from: float, bound_s: float) -> dict:
    """PURE. Story 27.6: samples (time, the victim holds its outbound connection to the honest peer). fail: a drop not re-made within the bound.
    invalid: the connection was never there before the churn, or was still down, inside the bound, when the readings ended."""
    if not any(up for at, up in samples if at <= churn_from):
        return {"verdict": "invalid", "reasons": ["no outbound connection to the honest peer was seen before the churn"], "drops": 0, "longest_down_s": None}
    drops, longest, since = 0, 0.0, None
    for at, up in samples:
        if since is None and not up:
            since, drops = at, drops + 1
        if since is not None:
            longest = max(longest, at - since)      # the first sample that is up again closes the gap, and counts in it
        if up:
            since = None
    out = {"drops": drops, "longest_down_s": round(longest, 1)}
    if longest > bound_s:
        return {"verdict": "fail", "reasons": [f"the outbound connection to the honest peer was down {longest:.0f} s, over the bound {bound_s:g} s"], **out}
    if since is not None:
        return {"verdict": "invalid", "reasons": ["the outbound connection to the honest peer was still down when the readings ended"], **out}
    return {"verdict": "pass", "reasons": [f"the outbound connection to the honest peer: {drops} drop(s), longest {longest:.0f} s (bound {bound_s:g} s)"], **out}


class OutboundWatch:
    """Story 27.6: samples whether the victim holds an outbound connection to the honest peer."""

    def __init__(self, victim: dict, honest: dict) -> None:
        self.victim, self.honest, self.samples, self.stop_flag = victim, honest, [], threading.Event()
        self.thread = threading.Thread(target=self._run, daemon=True)

    def one(self) -> None:
        try:
            self.samples.append((time.monotonic(), M.outbound_to(self.victim, self.honest)))
        except AN.Fail:
            pass      # a reading that failed is no reading

    def down_since(self) -> float | None:
        since = None
        for at, up in self.samples:
            since = None if up else since if since is not None else at
        return since

    def _run(self) -> None:
        while not self.stop_flag.is_set():
            self.one()
            self.stop_flag.wait(1)

    def __enter__(self):
        self.one()
        self.thread.start()
        return self

    def __exit__(self, *_exc):
        self.stop_flag.set()
        self.thread.join(timeout=60)
        self.one()


def churn_leg_verdict(churn: dict, control: dict, block: dict, block_control: dict, identities: int) -> dict:
    """PURE. `identity_churn.churn_verdict`'s word for the churn, the honest block, and its paused-victim control, which reads "pass" when the judge
    read RED."""
    if block_control["verdict"] != "pass":
        return {"verdict": "invalid", "reasons": ["the honest control (no attack) failed: " + "; ".join(block_control["reasons"])]}
    verdict = M.combine({"verdict": churn.get("verdict", "invalid"), "reasons": churn.get("reasons", [])}, block)
    if verdict["verdict"] == "pass" and identities < 10:
        return {"verdict": "invalid", "reasons": [f"only {identities} hostile identities opened a stream"]}
    if verdict["verdict"] == "pass" and control.get("verdict") != "pass":
        return {"verdict": "invalid", "reasons": ["the red control did not read red: " + "; ".join(control.get("reasons", []))]}
    return verdict


# ---------------------------------------------------------------------------------------------------------------------------------------------
# the live parts
# ---------------------------------------------------------------------------------------------------------------------------------------------
def listener_numbers() -> dict:
    """The node's own inbound limits, as its source writes them (the container's config sets none of them)."""
    listener, manager, p2p = (f.read_text() for f in (LISTENER_SOURCE, MANAGER_SOURCE, P2P_SOURCE))

    def find(pattern, text, what):
        m = re.search(pattern, text)
        if not m:
            raise AN.Fail(f"{what} is no longer written as this tool reads it")
        return int(m[1].replace("_", ""))

    return {"max_inbound": find(r"DEFAULT_MAX_INBOUND_CONNECTIONS: usize = ([0-9_]+);", manager + listener + p2p, "DEFAULT_MAX_INBOUND_CONNECTIONS"),
            "per_ip": find(r"max_inbound_connections_per_ip: ([0-9_]+),", manager, "max_inbound_connections_per_ip"),
            "handshakes_per_ip": find(r"listener_max_handshakes_per_ip: ([0-9_]+),", p2p, "listener_max_handshakes_per_ip"),
            "handshake_slots": find(r"max_simultaneous_inbound_connects: ([0-9_]+),", manager, "max_simultaneous_inbound_connects"),
            "rate_burst": find(r"HANDSHAKE_RATE_BURST: u32 = ([0-9_]+)", listener, "HANDSHAKE_RATE_BURST"),
            "range_addresses": find(r"INBOUND_RANGE_CAP_ADDRESSES: usize = ([0-9_]+);", listener, "INBOUND_RANGE_CAP_ADDRESSES")}


def now_text() -> str:
    return time.strftime("%Y-%m-%d %H:%M:%S")


def network_log(victim: dict) -> str:
    out = []
    for f in sorted(M.victim_log_dir(victim).glob("network*.log")):
        try:
            out.append(f.read_text(errors="replace"))
        except OSError:
            pass      # rolled away between the listing and the read
    return "\n".join(out)


def fresh_identity(n: dict) -> dict:
    """The stopped node gets an empty data directory and a new key: the victim has never reached it, and it holds no block."""
    AN.rm_container(n["name"])
    AN.safe_run_dir()
    nd = Path(n["dir"])
    if nd.parent.resolve() != AN.RUN.resolve():
        raise AN.Fail(f"refusing to delete {nd}: it is not under {AN.RUN}")
    shutil.rmtree(nd, ignore_errors=True)
    if nd.exists():
        raise AN.Fail(f"{nd} was not removed: the newcomer would keep its old key and blocks")
    cfg = nd / "localnet" / "config" / "config.toml"
    cfg.parent.mkdir(parents=True, exist_ok=True)
    presets = M.REPO / "node" / "common" / "config" / "presets"
    cfg.write_text("".join((presets / f"{f}.toml").read_text() + "\n" for f in AN.PRESETS))
    subprocess.run([str(AN.BIN / "agc_node"), "-b", str(nd), "--network", "localnet", "--init", "--disable-splash-screen"], stdin=subprocess.DEVNULL,
                   stdout=subprocess.DEVNULL, stderr=subprocess.DEVNULL, timeout=120, check=False)
    idf = nd / "localnet" / "config" / "base_node_id.json"
    if not idf.exists():
        raise AN.Fail(f"agc_node --init did not create {idf}")
    pk = json.loads("\n".join(ln for ln in idf.read_text().splitlines() if not ln.lstrip().startswith("//")))["public_key"]
    return {**n, "pk": pk}


def named(n: dict) -> str:
    return f'{n["pk"]}::/ip4/{n["v4"]}/tcp/{AN.PORTS["p2p"]}'


def newcomer(n: dict, victim: dict, timeout: float | None = None) -> dict:
    """Start an honest node that talks to the victim alone; time its HTTP port, its first block and its reaching the victim's tip. Then remove it."""
    timeout = CFG["newcomer_timeout_s"] if timeout is None else timeout
    want = AN.http_tip(victim["v4"])
    if not want:
        raise AN.Fail("the victim gave no tip")
    args = AN.node_args(n, None) + ["-p", f'base_node.pinned_peers=["{named(victim)}"]', "-p", "base_node.connect_only=true"]
    out = {"node": n["name"], "address": n["v4"], "target_height": want.get("height"), "http_up_s": None, "first_block_s": None, "synced_s": None,
           "inbound_at_victim": None}
    t0 = time.monotonic()
    try:
        AN.run_node_container(n, args)
        while time.monotonic() - t0 < timeout:
            tip = AN.http_tip(n["v4"], timeout=1.0)
            at = round(time.monotonic() - t0, 2)
            if tip:
                out["http_up_s"] = out["http_up_s"] if out["http_up_s"] is not None else at
                if (tip.get("height") or 0) > 0 and out["first_block_s"] is None:
                    out["first_block_s"] = at
                    out["inbound_at_victim"] = bool(inbound_from(AN.ss_of(victim["name"]), AN.PORTS["p2p"], {n["v4"]}))
                if (tip.get("height") or 0) >= want.get("height", 1):
                    out["synced_s"] = at
                    break
            time.sleep(0.25)
    finally:
        AN.rm_container(n["name"])
    out["first_block_after_up_s"] = newcomer_after_up(out)
    return out


def setup(chain: int, pin_newcomer: bool = False, peer: dict | None = None) -> tuple[dict, dict, list[dict], dict]:
    """The ten-container network; nodes 1 to 8 stopped; `chain` blocks; nodes 1 to 3 re-made as newcomers; the victim recreated (so that it dials
    its one honest peer, and, for the drain, pins newcomer 0). With `peer` (Story 27.6) that peer is outside the containers and node 0 is stopped too."""
    if AN.cmd_up(argparse.Namespace(nodes=M.CFG["nodes"], force=False)) != 0:
        raise AN.Fail("the address network did not come up")
    rec = AN.read_record()
    honest, victim = peer or rec["node"][0], rec["node"][-1]
    M.require_address_victim(victim)
    with ThreadPoolExecutor(8) as pool:
        list(pool.map(M.stop_ours, [n["name"] for n in rec["node"][0 if peer else 1:-1]]))
    AN.mine(honest, chain)
    tip = M.honest_tip(honest)
    if not tip or (not peer and AN.wait_tip(victim, tip["hash"], M.CFG["setup_wait_s"]) is None):
        raise AN.Fail("the victim did not reach the honest node's chain before the leg")
    fresh = [fresh_identity(n) for n in rec["node"][1:4]]
    M.log_the_status_line(victim)
    extra = ["-p", f'base_node.pinned_peers=["{named(fresh[0])}"]'] if pin_newcomer else []
    tries = M.recreate_until_it_dials(victim, honest, extra)
    if peer and AN.wait_tip(victim, tip["hash"], M.CFG["external_setup_wait_s"]) is None:
        raise AN.Fail("the victim did not reach the honest peer's chain before the leg")
    took = None
    if pin_newcomer:
        end = time.monotonic() + 30
        while took is None:
            took = next((ln[:300] for ln in M.log_since(victim, {}).splitlines() if "Pinned peers: 1 named" in ln), None)
            if took is None:
                if time.monotonic() > end:
                    raise AN.Fail("the victim's log never says it pinned one peer")
                time.sleep(1)
    return victim, honest, fresh, {"containers_brought_up": M.CFG["nodes"], "nodes_running_in_the_leg": "the victim and one honest peer, plus a newcomer when one is measured",
                                   "chain_height": chain, "victim_pins": fresh[0]["name"] if pin_newcomer else None,
                                   "pin_took_effect": took, "victim_dialled_the_honest_peer": True, "tries_until_it_dialled": tries}


class InboundPeak:
    """Samples the victim's established inbound connections from the hostile addresses."""

    def __init__(self, victim: dict, sources: set[str]) -> None:
        self.victim, self.sources = victim, sources
        self.per_address = self.total_hostile = self.total = self.samples = 0
        self.stop_flag = threading.Event()
        self.thread = threading.Thread(target=self._run, daemon=True)

    def one(self) -> None:
        try:
            conns = AN.ss_of(self.victim["name"])
        except AN.Fail:
            return
        self.samples += 1
        by = inbound_from(conns, AN.PORTS["p2p"], self.sources)
        self.per_address = max(self.per_address, max(by.values(), default=0))
        self.total_hostile = max(self.total_hostile, sum(by.values()))
        self.total = max(self.total, sum(1 for c in conns if c[1] == AN.PORTS["p2p"]))

    def _run(self) -> None:
        while not self.stop_flag.is_set():
            self.one()
            self.stop_flag.wait(1)

    def __enter__(self):
        self.thread.start()
        return self

    def __exit__(self, *_exc):
        self.stop_flag.set()
        self.thread.join(timeout=60)

    def reading(self) -> dict:
        return {"peak_per_hostile_address": self.per_address, "peak_hostile_total": self.total_hostile, "peak_inbound_total": self.total,
                "inbound_samples": self.samples}


def exec_probe(h: dict, victim: dict) -> dict:
    """The honest stream probe run INSIDE a hostile container, so from the attacking address: the red control."""
    AN.refuse_foreign(h["name"])
    r = AN.docker("exec", h["name"], *AN.tool_argv(victim, h, ["stream-probe", "--tries", "1"]), check=False, timeout=120)
    if r.returncode != 0:
        return {"opened": False, "error": f"tool exit {r.returncode}: {r.stderr[-300:]}", "broken": True}
    res = AN.parse_tool_json(r.stdout).get("results") or []
    return res[0] if res else {"opened": False, "error": "no result", "broken": True}


def start_attack(kind: str, victim: dict, hosts: list[dict], per_address: int) -> list[tuple[dict, subprocess.Popen]]:
    out = []
    for h in hosts:
        if kind == "raw":
            argv = ["docker", *AN.hostile_docker_args(h, h["name"]), "python3", "-c", SLOW_PROBE, victim["v4"], str(AN.PORTS["p2p"]), str(per_address),
                    str(CFG["raw_hold_s"]), str(CFG["reopen_pause_s"])]
        else:
            # `session-fill` keeps every identity's comms alive; its identity count is total sessions / sessions a peer, which the TOOL alone is told
            sub = ["session-fill", "--samples", "1", "--hold-secs", str(CFG["established_hold_s"]), "--target-property",
                   f"base_node.p2p.rpc_max_simultaneous_sessions={per_address}", "--target-property", "base_node.p2p.rpc_max_sessions_per_peer=1"]
            tool = AN.tool_argv(victim, h, sub)
            argv = ["docker", *AN.hostile_docker_args(h, h["name"]), *tool]
        out.append((h, subprocess.Popen(argv, stdout=subprocess.PIPE, stderr=subprocess.DEVNULL, text=True)))
    return out


def stop_attack(procs: list) -> None:
    for h, p in procs:
        try:
            AN.rm_container(h["name"])
        except AN.Fail as e:
            AN.say(f"cleanup: {e}")
        try:
            p.wait(timeout=30)
        except subprocess.TimeoutExpired:
            p.kill()


def status_of(victim: dict, marks: dict) -> dict:
    return M.parse_status(M.log_since(victim, marks))


def run_listener_leg(r: dict, numbers: dict, consts: dict) -> dict:
    limits = listener_numbers()
    name = r["name"]
    raw = r["attack"] == "raw"
    if name == "listener-slow-fleet":
        hosts, each = spread_addresses(r["hostile_addresses"]), CFG["sockets"]
    elif name == "listener-500":
        hosts, each = spread_addresses(CFG["total_addresses"], CFG["per_24"]), CFG["total_ids_per_address"]
    else:
        hosts, each = spread_addresses(1), CFG["sockets"] if raw else CFG["established_ids"]
    guards = {"listener-slow-one-address": ["per_ip", "handshake_rate_per_source"], "listener-slow-fleet": ["slots_full", "inbound_cap", "handshakes_per_network"],
              "listener-32": ["inbound_cap_per_ip"], "listener-500": ["inbound_cap", "inbound_cap_per_range", "inbound_cap_per_network"]}[name]
    sources = {h["v4"] for h in hosts}
    bound = M.gate_bound(consts, numbers, M.CFG["stream_blocks"])
    victim, honest, fresh, setup_info = setup(CFG["small_chain"])
    procs: list = []
    marks = M.log_marks(victim)
    with M.Sampler(lambda: M.read_container(victim["name"])) as sampler:
        control_block = M.mine_and_time(honest, victim, bound["bound_s"])
        control = newcomer(fresh[1], victim)
        baseline_probe = M.stranger_probe(victim)
        if not SD.probe_ok(baseline_probe):
            raise AN.Fail(f"the probe was not served with no attack: {baseline_probe}")
        since = now_text()
        with InboundPeak(victim, sources) as peak:
            try:
                procs = start_attack(r["attack"], victim, hosts, each)
                reports = []
                for _h, p in procs:
                    line = AN.read_line(p, CFG["armed_wait_s"])
                    if not line.strip():
                        raise AN.Fail("a hostile container printed no line")
                    reports.append(AN.parse_tool_json(line))
                AN.say(f"  {name}: attack armed from {len(procs)} address(es)")
                time.sleep(CFG["settle_s"])
                peak.one()
                red_probe = exec_probe(procs[0][0], victim)
                probes = [M.stranger_probe(victim) for _ in range(CFG["honest_probes"])]
                broke = [p["error"] for p in probes if str(p.get("error", "")).startswith("tool ")]
                if broke:
                    raise AN.Fail(f"an honest probe broke: {broke[0]}")
                under_block = M.mine_and_time(honest, victim, bound["bound_s"])
                under = newcomer(fresh[0], victim)
                peak.one()
                still_running = sum(1 for _h, p in procs if p.poll() is None)
                held = []
                if raw:
                    for _h, p in procs:
                        line = AN.read_line(p, CFG["raw_hold_s"] + 60)
                        held.append(AN.parse_tool_json(line) if line.strip() else {})
                tables = status_of(victim, marks)
                bans = M.ban_lines(M.log_since(victim, marks))
            finally:
                stop_attack(procs)
        after_probe = M.stranger_probe(victim)
    rolled = (M.victim_log_dir(victim) / "network.5.log").exists()      # the oldest lines are then gone: the counts are of what was kept
    counted = refusals(network_log(victim), since, sources)
    others = refusals(network_log(victim), since, {honest["v4"], AN.honest_address()["v4"], fresh[0]["v4"]})
    if red_probe.get("broken"):
        raise AN.Fail(f"the red-control probe broke: {red_probe.get('error')}")
    peaks = peak.reading()
    if not peaks["inbound_samples"]:
        raise AN.Fail("no sample of the victim's connections succeeded: the caps were not measured")
    readings = {"expected_guards": guards, "refusals": counted, "peak_per_address": peaks["peak_per_hostile_address"], "peak_total": peaks["peak_inbound_total"],
                "cap_per_address": None if raw else limits["per_ip"], "cap_total": None if raw else limits["max_inbound"], "red_probe_served": SD.probe_ok(red_probe), "newcomer": under,
                "probes_served": sum(SD.probe_ok(p) for p in probes),
                "control": control, "attack_still_running": still_running == len(procs), "block": M.honest_block_verdict(under_block, bound["bound_s"]),
                "block_control": M.honest_block_verdict(control_block, bound["bound_s"])}
    verdict = listener_leg_verdict(readings)
    if not raw:
        reports = [{k: x.get(k) for k in ("attacker_ids", "sessions_opened", "honest_peer")} for x in reports]
    return {"setup": setup_info, "node_limits": limits, "resources": M.resources(sampler.samples),
            "attack": {"kind": r["attack"], "addresses": sorted(sources), "per_address_asked": each, "reports": reports, "done": held,
                       "containers_running_when_measured": still_running},
            "guard_that_bit": {g: counted.get(g, 0) for g in guards}, "refusals_of_hostile_sources": counted, "refusals_of_honest_sources": others,
            "victim_log_rolled": rolled, **peaks,
            "honest_control": {"block_s_no_attack": control_block, "newcomer": control, "baseline_probe": baseline_probe},
            "red_control": {"read_red": not SD.probe_ok(red_probe), "what": "a stream probe from an attacking address", "probe": red_probe},
            "honest_probes_other_address": {"served": sum(SD.probe_ok(p) for p in probes), "of": len(probes), "answers": probes, "after_the_attack": after_probe},
            "newcomer_under_attack": under, "honest_block": {"seconds": under_block, "control_seconds": control_block, **bound},
            "tables": {"status_line": tables}, "victim_ban_lines": bans, **verdict}


def run_churn_leg(r: dict, numbers: dict, consts: dict, peer: dict | None = None) -> dict:
    bound = M.gate_bound(consts, numbers, M.CFG["stream_blocks"])
    victim, honest, _fresh, setup_info = setup(CFG["small_chain"], peer=peer)
    rec = AN.read_record()
    marks = M.log_marks(victim)
    watch = OutboundWatch(victim, honest) if peer else None
    standing: dict = {}

    def stand(when: str) -> None:
        if peer:
            standing[when] = M.peer_standing(M.log_since(victim, {}), honest)

    with M.Sampler(lambda: M.read_container(victim["name"])) as sampler, watch or contextlib.nullcontext():
        control_block = M.mine_and_time(honest, victim, bound["bound_s"])
        stand("before")
        churn_from = time.monotonic()
        since = now_text()
        box: dict = {}

        def churn() -> None:
            try:
                box["run"] = IC.one_run(rec, "churn", CFG["churn_minutes"], addresses=CFG["churn_addresses"])
            except Exception as e:      # noqa: BLE001
                box["error"] = f"{type(e).__name__}: {e}"[:400]

        t = threading.Thread(target=churn)
        t.start()
        time.sleep(CFG["churn_minutes"] * 60 / 2)
        stand("during")
        try:
            under_block = M.mine_and_time(honest, victim, bound["bound_s"])
        finally:
            t.join()
        if "run" not in box:
            raise AN.Fail(f"the churn broke: {box.get('error')}")
        tables = status_of(victim, marks)
        counted = refusals(network_log(victim), since, {h["v4"] for h in AN.hostile_addresses(CFG["churn_addresses"])})
        bans = M.ban_lines(M.log_since(victim, marks))
        if watch:      # a connection that is down now is given the whole bound to come back
            while (down := watch.down_since()) is not None and time.monotonic() - down <= bound["bound_s"]:
                time.sleep(1)
        stand("after")
    # after the sampler: the control pauses the victim
    control = IC.one_run(rec, "control", CFG["churn_control_minutes"], addresses=CFG["churn_addresses"])
    run = box["run"]
    verdict = churn_leg_verdict(run, control, M.honest_block_verdict(under_block, bound["bound_s"]), M.honest_block_verdict(control_block, bound["bound_s"]),
                                run["identities_opened_streams"])
    extra = {}
    if watch:
        outbound = outbound_verdict(watch.samples, churn_from, bound["bound_s"])
        verdict = M.combine(verdict, outbound, M.standing_verdict(standing["after"]))
        extra = {"outbound_to_honest_peer": {**outbound, "samples": len(watch.samples)}, "honest_peer_standing": standing}
    return {**extra, "setup": setup_info, "resources": M.resources(sampler.samples), "churn": run, "compressed": run["compression"],
            "not_churned": "the sync gate and the push slots (those scripts need Story 20.8's loopback network)",
            "refusals_of_hostile_sources": counted, "victim_ban_lines": bans,
            "honest_control": {"block_s_no_attack": control_block},
            "red_control": {"read_red": control.get("verdict") == "pass", "what": "the same judge on a PAUSED victim", "run": control},
            "honest_block": {"seconds": under_block, "control_seconds": control_block, **bound}, "tables": {"status_line": tables}, **verdict}


def drain_round(r: dict, victim: dict, who: dict, honest: dict | None, bound: dict | None, wait_s: float | None = None) -> dict:
    """One drain: the unread streams, a fresh stranger probe early, (the dialled peer's block,) the newcomer `who`, and a late probe."""
    hosts = AN.hostile_addresses(r["hostile_addresses"])
    procs: list = []
    marks = M.log_marks(victim)
    out: dict = {"newcomer": None, "probes": []}
    try:
        for h in hosts:
            sub = ["stream-drip", "--streams", str(r["hostile_ids"] // r["hostile_addresses"]), "--period-secs", str(M.CFG["never_read_period_s"]),
                   "--hold-secs", str(CFG["drain_hold_s"])]
            procs.append((h, subprocess.Popen(["docker", *AN.hostile_docker_args(h, h["name"]), *AN.tool_argv(victim, h, sub)], stdout=subprocess.PIPE,
                                              stderr=subprocess.DEVNULL, text=True)))
        opened = []
        for _h, p in procs:
            line = AN.read_line(p, AN.PLAN["line_wait_s"])
            if not line.strip():
                raise AN.Fail("a hostile container printed no line")
            opened.append(AN.parse_tool_json(line))
        out["client_said_opened"] = sum(o.get("streams_opened", 0) for o in opened)
        t0 = time.monotonic()

        def probe_at(at: float) -> None:
            time.sleep(max(0.0, t0 + at - time.monotonic()))
            real = round(time.monotonic() - t0, 1)
            p = M.stranger_probe(victim)
            if str(p.get("error", "")).startswith("tool "):
                raise AN.Fail(f"the stranger probe at {real} s broke: {p['error']}")
            out["probes"].append({"at_s": real, "served": SD.probe_ok(p), "answer": p})

        probe_at(CFG["early_probe_s"])
        if honest is not None:
            out["block_s"] = M.mine_and_time(honest, victim, bound["bound_s"])
        out["newcomer_started_at_s"] = round(time.monotonic() - t0, 1)
        out["newcomer"] = newcomer(who, victim, wait_s)
        own = "\n".join(f.read_text(errors="replace") for f in sorted(M.victim_log_dir(who).glob("*.log")))      # its data outlives its container
        out["newcomer_own_log"] = [ln[:400] for ln in own.splitlines() if "serving budget is spent" in ln or "sync.no_work_box" in ln][:6]
        probe_at(CFG["late_probe_s"])
        out["server_lines"] = AT.parse_serve_spent(M.log_since(victim, marks))
        out["tables"] = status_of(victim, marks)
        done = []
        for _h, p in procs:
            line = AN.read_line(p, CFG["drain_hold_s"] + 90)
            done.append(AN.parse_tool_json(line) if line.strip() else {})
        out["hostile_held_s"] = [d.get("held_s") for d in done]
    finally:
        for _h, p in procs:
            try:
                p.wait(timeout=30)
            except subprocess.TimeoutExpired:
                p.kill()
        for h in hosts:
            try:
                AN.rm_container(h["name"])
            except AN.Fail as e:
                AN.say(f"cleanup: {e}")
    return out


def run_drain_leg(r: dict, numbers: dict, consts: dict) -> dict:
    places = numbers["stranger_places"]
    bound = M.gate_bound(consts, numbers, M.CFG["stream_blocks"])
    victim, honest, fresh, setup_info = setup(CFG["drain_chain"], pin_newcomer=True)
    chosen_node, stranger_node, control_node = fresh
    with M.Sampler(lambda: M.read_container(victim["name"])) as sampler:
        control_block = M.mine_and_time(honest, victim, bound["bound_s"])
        control = []
        for _ in range(CFG["control_runs"]):
            control.append(newcomer(control_node, victim))
            control_node = fresh_identity(control_node)
        AN.say(f"  {r['name']}: no attack, first block after start-up {[c['first_block_after_up_s'] for c in control]} s")
        a = drain_round(r, victim, chosen_node, honest, bound)
        time.sleep(CFG["settle_s"])
        b = drain_round(r, victim, stranger_node, None, None, wait_s=CFG["stranger_timeout_s"])
    probes = [(p["at_s"], p["served"]) for p in a["probes"] + b["probes"]]
    verdict = drain_leg_verdict(control, a["newcomer"], b["newcomer"], a["server_lines"], b["server_lines"], places, probes,
                                M.honest_block_verdict(a.get("block_s"), bound["bound_s"]), M.honest_block_verdict(control_block, bound["bound_s"]),
                                stranger_probes=[(p["at_s"], p["served"]) for p in b["probes"]])
    return {"setup": setup_info, "resources": M.resources(sampler.samples), "stranger_places": places,
            "drained": "the strangers' sync STREAM PLACES. NOT drained: the serving bytes, the strangers' RandomX build bucket (see connection-legs.md)",
            "honest_control": {"block_s_no_attack": control_block, "newcomers": control},
            "red_control": {"read_red": "stranger_first_block_s" in verdict and (verdict["stranger_first_block_s"] is None
                                                                               or verdict["stranger_first_block_s"] > verdict["threshold_s"]),
                            "what": "the same drain, the newcomer a stranger (not pinned)"},
            "chosen_round": a, "stranger_round": b, "honest_block": {"seconds": a.get("block_s"), "control_seconds": control_block, **bound},
            "tables": {"status_line": a["tables"]}, **verdict}


RUNNERS = {"listener": run_listener_leg, "churn": run_churn_leg, "drain": run_drain_leg}


def run(r: dict, numbers: dict, consts: dict, peer: dict | None = None) -> dict:
    existing = AN.check_no_leftovers(*AN.all_prefixed())
    if existing:
        raise AN.Fail("an address network (or its remains) exists already: " + "; ".join(existing))
    try:
        return RUNNERS[r["runner"]](r, numbers, consts, *([peer] if peer else []))
    finally:
        M.teardown()
