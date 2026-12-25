#!/usr/bin/env python3
"""Story 27.4: a newcomer joins while strangers from several networks hold the inbound places of its first contacts. LocalNet test tooling, `[CANDIDATE]` (I-9).

ADDRESS MODE (Story 20.7's containers). The whole honest network is THREE FIRST CONTACTS (nodes 0 to 2, three /16s); the newcomer has a fresh identity,
an empty chain, a fourth /16 and a `seeds.toml` that names the three (Story 29.2). It knows no other honest node, so what it gets, it got from them.

  no-attackers             the newcomer alone: the figure beside the other two
  three-networks           attackers from three /16s at ALL THREE first contacts: a quarter of the inbound places a network (listener.rs
                           `INBOUND_NETWORK_SHARE`), so a quarter stays free
  four-networks-one-full   attackers from four /16s at ONE first contact, which is then full. JUDGED: the newcomer joins through the other two.
                           RECORDED, not judged: when it got a place on the full one, and a second newcomer that names the full one alone

WHAT THE ATTACKERS HOLD: inbound connection places (and, for the first 60 s, request sessions). WHAT THEY DO NOT HOLD: sync stream places and
handshake slots (`NOT_HELD`). A PASS here says nothing of those. A node over its reaper's soft limit closes connections of the largest sources at each
pool refresh, and the hostile tool does not redial, so an attacker container that lost places is replaced (`Refill`): that is the redial.

A run in which the attackers held nothing, or less than the plan, is NOT RUN, never a pass. The bound is printed and written to the result file
before each run.

    python3 testnet/scripts/newcomer_join.py --plan     the bound and the attackers of each run, from the source; no container
    python3 testnet/scripts/newcomer_join.py            the three runs, a fresh network each, torn down however it ends

Result: testnet/results/story-27-4/newcomer-join.json. Exit status: 0 every run passed, 1 a run failed, 2 a run was not run.
"""
from __future__ import annotations

import argparse
import json
import re
import signal
import statistics
import subprocess
import sys
import threading
import time
from pathlib import Path

HERE = Path(__file__).resolve().parent
REPO = HERE.parents[1]
sys.path.insert(0, str(HERE))
import addr_net as AN  # noqa: E402
import attack_matrix as M  # noqa: E402
import connection_legs as CL  # noqa: E402

OUT = REPO / "testnet" / "results" / "story-27-4" / "newcomer-join.json"
# Numbers live in dicts (test_liveness.Guard). The node's own limits are read from its source (`numbers`), not typed here.
CFG = {"contacts": 3, "plan_nodes": 4, "chain": 60, "first_hostile_range": 4, "per_24": 2, "addresses_per_network": 4, "newcomer_host": 100,
       "newcomer_v4_range": 3, "held_share": 0.95, "armed_wait_s": 600, "fill_wait_s": 300, "full_gap": 8, "refill_grace_s": 30, "hold_margin_s": 900, "mb_per_identity": 4,
       "sample_every_s": 1.0, "poll_s": 0.5, "tip_wait_s": 240}

RUNS = (
    {"name": "no-attackers", "networks": 0, "attacked": []},
    {"name": "three-networks", "networks": 3, "attacked": [0, 1, 2]},
    {"name": "four-networks-one-full", "networks": 4, "attacked": [0]},
)

NOT_HELD = {
    "sync stream places": "NOT HELD. The hostile tool opens each stream once and the node frees an unread one after its idle limit, so it cannot keep them for a "
                          "whole join (push_slots.rs, `StreamSessions` and `ServingBudget`).",
    "handshake slots": "NOT HELD: no silent sockets are opened (the `listener-slow-fleet` leg of attack_matrix.py asks that).",
    "request sessions": "opened when the attack is armed; the node closes an idle one after `rpc_idle_session_timeout`, so they are not held for the whole join.",
}

SOURCES = {"listener": CL.LISTENER_SOURCE,
           "gate": M.SOURCES["gate"],
           "poll": M.SOURCES["poll"],
           "dht": REPO / "node" / "comms" / "dht" / "src" / "config.rs",
           "reaper": REPO / "node" / "comms" / "core" / "src" / "connectivity" / "config.rs"}


# ---------------------------------------------------------------------------------------------------------------------------------------------
# pure parts
# ---------------------------------------------------------------------------------------------------------------------------------------------
def numbers() -> dict:
    """The node's limits and waits as its source writes them. The containers set none of them."""
    n = CL.listener_numbers()
    listener, reaper, dht = (SOURCES[k].read_text() for k in ("listener", "reaper", "dht"))

    def find(pattern, text, what):
        m = re.search(pattern, text)
        if not m:
            raise AN.Fail(f"{what} is no longer written as this tool reads it")
        return int(m[1].replace("_", ""))

    n["network_share"] = n["max_inbound"] // find(r"pub const INBOUND_NETWORK_SHARE: usize = ([0-9_]+);", listener, "INBOUND_NETWORK_SHARE")
    find(r"DEFAULT_REAPER_INBOUND_SOFT_LIMIT: usize = DEFAULT_MAX_INBOUND_CONNECTIONS / 5 \* (4);", reaper, "DEFAULT_REAPER_INBOUND_SOFT_LIMIT")
    n["reaper_soft_limit"] = n["max_inbound"] // 5 * 4
    # the node sets the comms pool refresh, which redials a seed, from this (p2p initialization.rs `with_connection_pool_refresh_interval`)
    n["refresh_s"] = find(r"update_interval: Duration::from_secs\(([0-9]+) \* 60\),", dht, "connectivity.update_interval") * 60
    for key, src, name in (("TIP_TIMEOUT", "poll", "TIP_TIMEOUT"), ("PER_BLOCK_BUDGET", "gate", "PER_BLOCK_BUDGET"), ("SYNC_SLACK", "gate", "SYNC_SLACK")):
        n[key] = M.source_seconds(SOURCES[src].read_text(), name)
    return n


def stated_bound(n: dict, blocks: int) -> dict:
    """PURE. The time a newcomer has to reach the tip, the same for all three runs, stated before each."""
    contact = CFG["contacts"] * n["refresh_s"]
    sync = n["PER_BLOCK_BUDGET"] * blocks + n["SYNC_SLACK"]
    total = contact + n["TIP_TIMEOUT"] + sync
    return {"bound_s": total, "blocks": blocks, "first_contact_s": contact, "tip_answer_s": n["TIP_TIMEOUT"], "sync_ceiling_s": sync,
            "text": f"{total} s = {contact} s to reach a first contact (the {CFG['contacts']} are each tried once, one a pool refresh of {n['refresh_s']} s, "
                    f"manager.rs `redial_seeds`) + {n['TIP_TIMEOUT']} s for its tip (agc_peer_sync.rs TIP_TIMEOUT) + {sync} s, the node's own ceiling "
                    f"for a sync of {blocks} blocks (agc_sync_gate.rs `sync_ceiling`)"}


def hostile_plan(networks: int, attacked: list[int]) -> list[dict]:
    """PURE. For each attacking /16 and each attacked first contact, `addresses_per_network` containers, two to a /24 (so that the per-/24 cap lets the
    network reach its share), each with its own address."""
    out = []
    for net in range(networks):
        second = 240 + CFG["first_hostile_range"] + net
        for t in attacked:
            for a in range(CFG["addresses_per_network"]):
                v4 = f"10.{second}.{a // CFG['per_24']}.{AN.PLAN['hostile_host_base'] + t * CFG['per_24'] + a % CFG['per_24']}"
                v6 = f"fd20:{0x7a00 + AN.PLAN['hostile_v6_range']:x}::{0x100 + len(out):x}"
                out.append({"name": f"{AN.PREFIX}hostile-{net}-{t}-{a}", "v4": v4, "v6": v6, "v4_range": AN.v4_range_of(v4), "target": t, "network": net})
    return out


def newcomer_spec(k: int, run_dir: Path) -> dict:
    """PURE. The newcomer's container: in the fourth /16, where no first contact and no attacker is."""
    return {"i": CFG["plan_nodes"] + k, "name": f"{AN.PREFIX}newcomer{k}", "v4": f"10.{240 + CFG['newcomer_v4_range']}.0.{CFG['newcomer_host'] + k}",
            "v6": f"fd20:7a00::{CFG['newcomer_host'] + k:x}", "dir": str(run_dir / f"newcomer{k}"), "host_grpc": AN.PORTS["host_grpc_base"] + 20 + k}


def planned_places(n: dict, networks: int) -> int:
    """PURE. The places the attack sets out to hold on an attacked contact. The other first contacts may hold one each."""
    return min(networks * n["network_share"], n["max_inbound"] - (CFG["contacts"] - 1))


def floor_places(n: dict, networks: int) -> int:
    """PURE. The least the attackers must have held (median of the samples). A full node is reaped down to the soft limit each refresh and filled again."""
    return int(CFG["held_share"] * min(planned_places(n, networks), n["reaper_soft_limit"]))


def full_places(n: dict, networks: int) -> int:
    """PURE. What the attack must stand at when the newcomer starts, and below which it is refilled: the plan, less a few dials that may be lost."""
    return planned_places(n, networks) - CFG["full_gap"]


def to_replace(counts: dict, hosts: list[dict], started: dict, now: float, target: int, per_ip: int) -> dict | None:
    """PURE. `counts` {attacker address: places} on one contact, `hosts` the containers that attack it. The container to replace: the one that holds
    the fewest, while the contact is under `target`. None while a young container may still be dialling."""
    if sum(counts.values()) >= target:
        return None
    ready = [h for h in hosts if now - started[h["name"]] >= CFG["refill_grace_s"] and counts.get(h["v4"], 0) < per_ip]
    return min(ready, key=lambda h: (counts.get(h["v4"], 0), started[h["name"]])) if ready else None


def held_summary(samples: list[dict], attacked: list[int]) -> dict:
    """PURE. `samples` are {contact index: places the attackers hold}."""
    out = {}
    for t in attacked:
        seen = [s[t] for s in samples if t in s]
        out[str(t)] = {"samples": len(seen), "min": min(seen, default=0), "median": statistics.median(seen) if seen else 0, "max": max(seen, default=0)}
    return out


def verdict(r: dict) -> dict:
    """PURE. r: name, networks, attacked, bound_s, floor, full, held (`held_summary`), places_before_the_newcomer, attackers_running, control (the
    verdict word of the run without attackers), newcomer {http_up_s, synced_s}. PASS, FAIL or NOT RUN.
    An attack run is NOT RUN when the run without attackers did not pass, when the attackers held nothing, when they ended before the newcomer was
    measured, or when the newcomer joined although they held less than the floor (or were not at full strength when it started). A newcomer that did NOT join while they held something is a FAIL:
    a weaker attack than planned was already enough."""
    def word(w, why):
        return {"verdict": w, "reasons": [why]}

    n = r.get("newcomer") or {}
    if n.get("http_up_s") is None:
        return word("NOT RUN", "the newcomer never started: nothing was measured")
    joined = n.get("synced_s") is not None and n["synced_s"] <= r["bound_s"]
    took = f"the newcomer reached the tip in {n['synced_s']} s" if n.get("synced_s") is not None else "the newcomer did not reach the tip"
    if r["networks"]:
        if r.get("control") != "PASS":
            return word("NOT RUN", "the run without attackers did not pass, so nothing here could be laid to the attack")
        held = r.get("held") or {}
        empty = [t for t in r["attacked"] if not held.get(str(t), {}).get("median")]
        if empty:
            return word("NOT RUN", f"the attackers held nothing at first contact(s) {empty}")
        if not r.get("attackers_running"):
            return word("NOT RUN", "an attacking container had ended before the newcomer was measured")
        under = {t: held[str(t)]["median"] for t in r["attacked"] if held[str(t)]["median"] < r["floor"]}
        if joined and under:
            return word("NOT RUN", f"the attackers held fewer than {r['floor']} places (median, by first contact: {under}): an easier attack than the one stated")
        before = r.get("places_before_the_newcomer") or {}
        short = {t: before.get(t, before.get(str(t), 0)) for t in r["attacked"]}
        short = {t: v for t, v in short.items() if v < r["full"]}
        if joined and short:
            return word("NOT RUN", f"the attack was not at full strength ({r['full']} places) when the newcomer started (by first contact: {short})")
    if not joined:
        return word("FAIL", f"{took} inside the stated {r['bound_s']} s")
    return word("PASS", f"{took}, inside the stated {r['bound_s']} s")


def exit_status(words: list[str]) -> int:
    """PURE. 1 a run failed; else 2 a run was not run (or there is none); else 0."""
    if "FAIL" in words:
        return 1
    return 0 if words and all(w == "PASS" for w in words) else 2


def scrub(x, homes: tuple[str, ...] | None = None):
    """PURE. The result file is committed: no home folder and no checkout path in it."""
    homes = homes or (str(REPO), str(Path.home()))
    if isinstance(x, dict):
        return {k: scrub(v, homes) for k, v in x.items()}
    if isinstance(x, (list, tuple)):
        return [scrub(v, homes) for v in x]
    if isinstance(x, str):
        for h in homes:
            x = x.replace(h, "~")
    return x


def write(out: Path, doc: dict) -> None:
    out.parent.mkdir(parents=True, exist_ok=True)
    out.write_text(json.dumps(scrub(doc), indent=1) + "\n")


# ---------------------------------------------------------------------------------------------------------------------------------------------
# the live parts
# ---------------------------------------------------------------------------------------------------------------------------------------------
class Held:
    """Samples, on each attacked first contact, the established inbound connections from the attackers' addresses."""

    def __init__(self, contacts: list[dict], hosts: list[dict]) -> None:
        self.contacts = contacts
        self.sources = {t: {h["v4"] for h in hosts if h["target"] == t} for t in sorted({h["target"] for h in hosts})}
        self.samples: list[dict] = []
        self.stop_flag = threading.Event()
        self.thread = threading.Thread(target=self._run, daemon=True)

    def by_source(self) -> dict:
        got = {}
        for t, sources in self.sources.items():
            try:
                conns = AN.ss_of(self.contacts[t]["name"], established=True)
            except AN.Fail:
                continue      # no reading is not a reading of nothing
            got[t] = dict(CL.inbound_from(conns, AN.PORTS["p2p"], sources))
        return got

    def one(self) -> dict:
        return {t: sum(c.values()) for t, c in self.by_source().items()}

    def _run(self) -> None:
        while not self.stop_flag.is_set():
            self.samples.append(self.one())
            self.stop_flag.wait(CFG["sample_every_s"])

    def __enter__(self):
        self.thread.start()
        return self

    def __exit__(self, *_exc):
        self.stop_flag.set()
        self.thread.join(timeout=120)


class Refill:
    """Replaces, one at a time a contact, the attacker containers that lost places (`to_replace`). `procs` is changed in place."""

    def __init__(self, held: Held, procs: list, start, target: int, per_ip: int) -> None:
        self.held, self.procs, self.start, self.target, self.per_ip = held, procs, start, target, per_ip
        self.started = {h["name"]: time.monotonic() for h, _p in procs}
        self.replaced = 0
        self.lock = threading.Lock()      # a container being replaced is not one that ended
        self.stop_flag = threading.Event()
        self.thread = threading.Thread(target=self._run, daemon=True)

    def step(self) -> None:
        for t, counts in self.held.by_source().items():
            h = to_replace(counts, [h for h, _p in self.procs if h["target"] == t], self.started, time.monotonic(), self.target, self.per_ip)
            if h is None or self.stop_flag.is_set():
                continue
            k = next(i for i, (x, _p) in enumerate(self.procs) if x["name"] == h["name"])
            with self.lock:
                CL.stop_attack([self.procs[k]])
                self.procs[k] = self.start([h])[0]
            self.started[h["name"]] = time.monotonic()
            self.replaced += 1

    def all_running(self) -> bool:
        with self.lock:
            return all(p.poll() is None for _h, p in self.procs)

    def _run(self) -> None:
        while not self.stop_flag.is_set():
            try:
                self.step()
            except AN.Fail as e:
                AN.say(f"refill: {e}")
            self.stop_flag.wait(CFG["sample_every_s"])

    def __enter__(self):
        if self.procs:
            self.thread.start()
        return self

    def __exit__(self, *_exc):
        self.stop_flag.set()
        if self.thread.is_alive():
            self.thread.join(timeout=180)


def join(spec: dict, named: list[dict], target: str, bound_s: float) -> dict:
    """A fresh node whose `seeds.toml` names `named`: the time to its HTTP port, to a connection with each contact, and to the tip `target`."""
    n = CL.fresh_identity(spec)
    config = Path(n["dir"]) / "localnet" / "config"
    (config / "seeds.toml").write_text("peer_seeds = " + json.dumps([CL.named(c) for c in named]) + "\n")
    out = {"address": n["v4"], "names": [c["name"] for c in named], "http_up_s": None, "connected_s": {}, "synced_s": None, "seeds_file_read": False}
    since = CL.now_text()
    t0 = time.monotonic()
    try:
        AN.run_node_container(n, AN.node_args(n, None))
        while time.monotonic() - t0 < bound_s:
            tip = AN.http_tip(n["v4"], timeout=1.0)
            at = round(time.monotonic() - t0, 2)
            if tip and out["http_up_s"] is None:
                out["http_up_s"] = at
            try:
                peers = {(c[2], c[3]) for c in AN.ss_of(n["name"], established=True)}
            except AN.Fail:
                peers = set()
            for c in named:
                if (c["v4"], AN.PORTS["p2p"]) in peers:
                    out["connected_s"].setdefault(c["name"], at)
            if tip and tip.get("hash") == target:
                out["synced_s"] = at
                break
            time.sleep(CFG["poll_s"])
    finally:
        AN.rm_container(n["name"])
    logs = "\n".join(f.read_text(errors="replace") for f in sorted(M.victim_log_dir(n).glob("*.log")))
    out["seeds_file_read"] = f"{len(named)} first contact(s) read from" in logs
    out["refused_by"] = {c["name"]: CL.refusals(CL.network_log(c), since, {n["v4"]}) for c in named}
    return out


def start_attack(contacts: list[dict], hosts: list[dict], per_address: int, hold_s: int) -> list:
    procs = []
    sub = ["session-fill", "--samples", "1", "--hold-secs", str(hold_s), "--target-property",
           f"base_node.p2p.rpc_max_simultaneous_sessions={per_address}", "--target-property", "base_node.p2p.rpc_max_sessions_per_peer=1"]
    for h in hosts:
        argv = ["docker", *AN.hostile_docker_args(h, h["name"]), *AN.tool_argv(contacts[h["target"]], h, sub)]
        procs.append((h, subprocess.Popen(argv, stdout=subprocess.PIPE, stderr=subprocess.DEVNULL, text=True)))
    return procs


def arm(procs: list, attacked: list[int]) -> dict:
    """Waits for every attacker's report line: what it says it opened, by first contact."""
    said = {str(t): {"identities": 0, "sessions_opened": 0} for t in attacked}
    end = time.monotonic() + CFG["armed_wait_s"]
    for h, p in procs:
        line = AN.read_line(p, max(1.0, end - time.monotonic()))
        if not line.strip():
            raise AN.Fail(f"{h['name']} printed no report: it ended, or {CFG['armed_wait_s']} s passed")
        rep = AN.parse_tool_json(line)
        said[str(h["target"])]["identities"] += rep.get("attacker_ids", 0)
        said[str(h["target"])]["sessions_opened"] += rep.get("sessions_opened", 0)
    return said


def run_one(r: dict, n: dict, bound: dict, control: str | None, force: bool) -> dict:
    hosts = hostile_plan(r["networks"], r["attacked"])
    need = len(hosts) * n["per_ip"] * CFG["mb_per_identity"]
    if AN.cmd_up(argparse.Namespace(nodes=CFG["plan_nodes"], force=force)) != 0:
        raise AN.Fail("the address network did not come up")
    nodes = AN.read_record()["node"]
    contacts = nodes[:CFG["contacts"]]
    for c in contacts:
        M.require_address_victim(c)
    for extra in nodes[CFG["contacts"]:]:      # the address plan needs four nodes: the fourth is not part of the network
        AN.rm_container(extra["name"])
    AN.mine(contacts[0], CFG["chain"])
    target = AN.single_tip(contacts, CFG["tip_wait_s"])
    if need > AN.mem_available_mb() and not force:
        raise AN.Fail(f"about {need} MB are needed for {len(hosts)} attacking containers, {AN.mem_available_mb()} MB are available (--force)")
    out = {"first_contacts": [{"name": c["name"], "address": c["v4"]} for c in contacts], "target_tip": target, "floor": 0, "held": {},
           "attack": {"containers": len(hosts), "addresses": [h["v4"] for h in hosts], "identities_per_address": n["per_ip"]}, "attackers_running": True,
           "control": control}
    spec, solo_spec = newcomer_spec(0, AN.RUN), newcomer_spec(1, AN.RUN)
    procs: list = []
    since = CL.now_text()
    def start(which):
        return start_attack(contacts, which, n["per_ip"], CFG["armed_wait_s"] + CFG["fill_wait_s"] + 2 * bound["bound_s"] + CFG["hold_margin_s"])

    try:
        if hosts:
            out["floor"] = floor_places(n, r["networks"])
            out["full"] = full_places(n, r["networks"])
            out["planned_places"] = planned_places(n, r["networks"])
            procs = start(hosts)
            out["attack"]["said"] = arm(procs, r["attacked"])
        with Held(contacts, hosts) as held, Refill(held, procs, start, out.get("full", 0), n["per_ip"]) as refill:
            if hosts:
                end = time.monotonic() + CFG["fill_wait_s"]
                while True:
                    now = held.one()
                    if all(now.get(x, 0) >= out["full"] for x in r["attacked"]) or time.monotonic() >= end:
                        break
                    time.sleep(CFG["sample_every_s"])
                out["places_before_the_newcomer"] = now
            first = len(held.samples)
            out["newcomer"] = join(spec, contacts, target, bound["bound_s"])
            during = held.samples[first:] + ([held.one()] if hosts else [])
            out["held"] = held_summary(during, r["attacked"])
            out["attackers_running"] = refill.all_running()
            if r["name"] == "four-networks-one-full":
                full = contacts[r["attacked"][0]]
                first = len(held.samples)
                when = held.one()
                solo = join(solo_spec, [full], target, bound["bound_s"])
                out["full_one"] = {"judged": False, "name": full["name"],
                                   "newcomer_naming_all_three": {"connected_s": out["newcomer"]["connected_s"].get(full["name"]),
                                                                 "refused_by_guard": out["newcomer"]["refused_by"].get(full["name"])},
                                   "newcomer_naming_it_alone": solo, "places_when_it_started": when,
                                   "held": held_summary(held.samples[first:], r["attacked"]),
                                   "attackers_running": refill.all_running()}
            out["attack"]["containers_replaced"] = refill.replaced
        out["refusals_of_attackers"] = {contacts[t]["name"]: CL.refusals(CL.network_log(contacts[t]), since, {h["v4"] for h in hosts if h["target"] == t})
                                        for t in r["attacked"]}
    finally:
        CL.stop_attack(procs)
    return out


def run_all(out: Path, force: bool, runs=RUNS) -> int:
    n = numbers()
    bound = stated_bound(n, CFG["chain"])
    existing = AN.check_no_leftovers(*AN.all_prefixed())
    if existing:
        raise AN.Fail("an address network (or its remains) exists already: " + "; ".join(existing))
    doc = {"story": "27.4", "scope": "three first contacts and a newcomer in containers on one machine, one bridge: not propagation, not independence",
           "repo_head": AN.run(["git", "-C", REPO, "rev-parse", "HEAD"], check=False).stdout.strip(), "node_limits": n, "not_held_by_the_attack": NOT_HELD,
           "runs": {}}
    control = None
    for r in runs:
        rec = {"networks": r["networks"], "attacked": r["attacked"], "bound": bound, "bound_s": bound["bound_s"],
               "started": time.strftime("%Y-%m-%d %H:%M:%S %z"), "verdict": "NOT RUN", "reasons": ["started and not finished"]}
        AN.say(f"{r['name']}: BOUND, stated before the run: {bound['text']}")
        doc["runs"][r["name"]] = rec
        write(out, doc)
        try:
            rec.update(run_one(r, n, bound, control, force))
            rec.update(verdict({**rec, "name": r["name"]}))
        except Exception as e:      # noqa: BLE001. A run that broke is not run; the next one still is
            rec.update({"verdict": "NOT RUN", "reasons": [f"the run broke: {type(e).__name__}: {e}"[:600]]})
        finally:
            try:
                M.teardown()
            except AN.Fail as e:
                rec["teardown"] = str(e)
                raise
            finally:
                write(out, doc)
        if not r["networks"]:
            control = rec["verdict"]
        held = {t: v["median"] for t, v in (rec.get("held") or {}).items()}
        AN.say(f"{r['name']}: {rec['verdict']} (bound {bound['bound_s']} s, measured {(rec.get('newcomer') or {}).get('synced_s')} s, places held "
               f"{held or 'none'}): {rec['reasons']}")
    AN.say(f"wrote {out}")
    return exit_status([x["verdict"] for x in doc["runs"].values()])


def main(argv: list[str] | None = None) -> int:
    ap = argparse.ArgumentParser(description=__doc__, formatter_class=argparse.RawDescriptionHelpFormatter)
    ap.add_argument("--plan", action="store_true", help="print the bound and the attackers of each run; start nothing")
    ap.add_argument("--force", action="store_true", help="start although memory looks short")
    ap.add_argument("--out", type=Path, default=OUT)
    a = ap.parse_args(argv)

    def ended(signum, _frame):
        raise SystemExit(128 + signum)

    signal.signal(signal.SIGTERM, ended)      # so that the teardown runs
    try:
        if a.plan:
            n = numbers()
            print("bound, the same for every run: " + stated_bound(n, CFG["chain"])["text"])
            for r in RUNS:
                hosts = hostile_plan(r["networks"], r["attacked"])
                tail = f", at least {floor_places(n, r['networks'])} places held on each attacked contact" if hosts else ""
                print(f"{r['name']}: {len(hosts)} attacking containers, {len(hosts) * n['per_ip']} identities, attacked contacts {r['attacked']}{tail}")
            return 0
        tool = AN.EX / "agc_hostile_peer"
        if not tool.is_file():
            raise AN.Fail(f"{tool} is missing: build it (cd node && cargo build --release --locked --no-default-features -p agc_node --bins --example agc_hostile_peer)")
        return run_all(a.out, a.force)
    except AN.Fail as e:
        print(f"newcomer_join: {e}", file=sys.stderr)
        return 2


if __name__ == "__main__":
    sys.exit(main())
