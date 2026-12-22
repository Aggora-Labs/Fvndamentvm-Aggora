#!/usr/bin/env python3
"""Story 20.27a (D-834): a FRESH node's start with one hostile seed among three, on Story 20.7's network of real addresses.

The network is `addr_net.py`'s (ten nodes, one container and one address each). A new node is then started, in a container of its own, with
configured seed PEERS (`p2p.seeds.peer_seeds`; no DNS), in this order:

    baseline  an address where nothing answers, then one honest node of the network (no hostile seed: what this network gives anyway)
    main      one hostile (`agc_hostile_peer seed`), the silent address, the same honest node
    control   three hostile seeds, nothing else: the node must NOT reach the network, which shows the leg can fail

Every case observes the whole window. Read inside the new node's container (`ss`): the most HONEST nodes it held connections to that it had
dialled itself, at one moment. Read from its log: every honest node it ever dialled. "Synced": its tip is the tip the network mined after it
started. A run in which a hostile seed was never asked for its peer list shows nothing and is `invalid`.

THE CRITERION (the room's ruling, Jean, 2026-12-07, fixed BEFORE the three samples were taken; the two earlier runs, `seed-leg-run1.json` and
`seed-leg-run2-history.json`, are history and stand unedited: run 1 demanded 4 honest nodes at once, run 2 compared the links held at once with the
baseline, 2 against 3, on one sample, which is noise): per sample, the main case (two honest seeds plus one hostile) is GREEN when (a) the node reaches
the network's tip within the window and (b) it dialled at least `pool_min` (8) distinct honest nodes over the window; the baseline records the same
two numbers (a baseline sample failing (a) or (b) makes the leg INCONCLUSIVE, never green); the control (all three seeds hostile) is green when the
node does NOT reach the tip. The links held at once are recorded and NOT judged. The leg passes only if every main and every control sample is green.
Three samples of each case; thresholds are frozen after them. It is NOT a demand for a full pool: the first run (`testnet/results/story-20-27a/seed-leg-run1.json`) asked for 4 at once and read 2,
because the node's discovery closes the links it opens and the other nodes then dial the newcomer, which leaves it nobody to dial.

    python3 testnet/scripts/seed_leg.py [--out FILE]      brings the network up, runs the three cases, tears everything down

Exit status: 0 all as expected, 1 a case failed, 2 invalid or the leg did not run. One machine, one kernel, one operator: nothing here shows
propagation or independence. LocalNet test tooling. `[CANDIDATE]`; nothing clears I-9.
"""
from __future__ import annotations

import argparse
import json
import os
import shutil
import subprocess
import sys
import time
from pathlib import Path

HERE = Path(__file__).resolve().parent
sys.path.insert(0, str(HERE))
import addr_net as AN  # noqa: E402

# This leg's own numbers (a dict, as in addr_net.py). `pool_min`: more honest nodes than the one honest seed, so the rest were learnt through it.
# `window_s`: a fresh node makes its first connection only at the DHT pool's first refresh, about 120 s after start, and fills the pool after.
LEG = {"nodes": 10, "history": 12, "after": 2, "pool_min": 8, "samples": 3, "window_s": 330, "poll_s": 3, "seed_line_s": 90, "seed_max_s": 900,
       "log_lines": 40}
VICTIM = {"name": f"{AN.PREFIX}victim", "v4": "10.247.0.10", "v6": "fd20:7a03::99"}
SILENT_V4 = "10.247.0.200"      # inside the network, and no container holds it


# ---------------------------------------------------------------------------------------------------------------------------------------------
# pure
# ---------------------------------------------------------------------------------------------------------------------------------------------
def outbound_of(conns: list[tuple[str, int, str, int]], honest_ips: set[str], p2p_port: int) -> set[str]:
    """The honest nodes this node DIALLED: the far end is the node's listening port."""
    return {ph for _lh, lp, ph, pp in conns if pp == p2p_port and lp != p2p_port and ph in honest_ips}


def case_verdict(case: str, seen: dict, pool_min: int, baseline: dict | None = None) -> tuple[str, list[str]]:
    """`green`, `red` or `invalid` for one case from what was read."""
    unused = [name for name, asked in seen["hostile_asked"].items() if not asked]
    if case != "baseline" and (not seen["hostile_asked"] or unused):
        return "invalid", [f"a hostile seed was never asked for its peer list by the new node: {unused or 'there is none'}"]
    at_once, ever, synced = seen["honest_dialled_max"], len(seen["honest_dialled_ever"]), seen["synced_after_s"] is not None
    why = []
    if case == "control":
        # RULING of the room (Jean, 2026-12-07, fixed BEFORE the three samples): with every seed hostile the node must not reach the tip.
        if synced:
            why.append("with every seed hostile it still reached the network's tip")
    else:
        # (a) the tip within the window, and (b) at least `pool_min` distinct honest nodes dialled over the window. The links held at once
        # (`honest_dialled_max`) are recorded and NOT judged: ten nodes cannot fill a pool target of 12 and the node closes its own links by design.
        if not synced:
            why.append("it did not reach the network's tip")
        if ever < pool_min:
            why.append(f"it dialled {ever} honest node(s) in all, {pool_min} are needed")
    return ("red" if why else "green"), why


def dialled_ever(log: list[str], honest_ips: set[str], p2p_port: int) -> set[str]:
    """Every honest node the comms log shows as an OUTBOUND connection."""
    out = set()
    for ln in log:
        if "PeerConnected(" in ln and "Direction: Outbound" in ln:
            out |= {ip for ip in honest_ips if f"/ip4/{ip}/tcp/{p2p_port}," in ln}
    return out


# ---------------------------------------------------------------------------------------------------------------------------------------------
# containers
# ---------------------------------------------------------------------------------------------------------------------------------------------
def init_identity(d: Path) -> tuple[str, Path]:
    shutil.rmtree(d, ignore_errors=True)
    cfg = d / "localnet" / "config" / "config.toml"
    cfg.parent.mkdir(parents=True, exist_ok=True)
    presets = AN.REPO / "node" / "common" / "config" / "presets"
    cfg.write_text("".join((presets / f"{f}.toml").read_text() + "\n" for f in AN.PRESETS))
    subprocess.run([str(AN.BIN / "agc_node"), "-b", str(d), "--network", "localnet", "--init", "--disable-splash-screen"],
                   stdin=subprocess.DEVNULL, stdout=subprocess.DEVNULL, stderr=subprocess.DEVNULL, timeout=120, check=False)
    idf = d / "localnet" / "config" / "base_node_id.json"
    if not idf.exists():
        raise AN.Fail(f"agc_node --init did not create {idf}")
    pk = json.loads("\n".join(ln for ln in idf.read_text().splitlines() if not ln.lstrip().startswith("//")))["public_key"]
    return pk, cfg


def seed_lines(name: str) -> list[dict]:
    out = AN.docker("logs", name, check=False, timeout=30).stdout
    rows = []
    for ln in out.splitlines():
        if ln.startswith("{"):
            try:
                rows.append(json.loads(ln))
            except ValueError:
                pass
    return rows


def start_hostile(h: dict, donor: dict, junk: bool) -> dict:
    argv = ["/agc/bin/agc_hostile_peer", "--listen-ip", h["v4"], "seed", "--donor-pubkey", donor["pk"],
            "--donor-addr", f"/ip4/{donor['v4']}/tcp/{AN.PORTS['p2p']}", "--max-secs", str(LEG["seed_max_s"]), *(["--junk"] if junk else [])]
    AN.docker(*AN.hostile_docker_args(h, h["name"], detach=True), *argv)
    end = time.monotonic() + LEG["seed_line_s"]
    while time.monotonic() < end:
        for row in seed_lines(h["name"]):
            if row.get("phase") == "listening":
                return {"name": h["name"], "v4": h["v4"], "junk": junk, "seed": f"{row['pubkey']}::{row['addr']}"}
        time.sleep(1)
    raise AN.Fail(f"{h['name']} did not say it listens: {AN.docker('logs', h['name'], check=False).stderr[-400:]}")


def start_victim(case: str, seeds: list[str]) -> Path:
    d = AN.RUN / f"seedleg-{case}"
    init_identity(d)
    args = AN.node_args({**VICTIM, "dir": str(d)}, None) + ["-p", f"localnet.p2p.seeds.peer_seeds={','.join(seeds)}"]
    AN.docker("run", "-d", "-i", "--name", VICTIM["name"], "--label", f"{AN.LABEL_K}={AN.LABEL_V}", "--user", f"{os.getuid()}:{os.getgid()}",
              "--network", AN.NET, "--ip", VICTIM["v4"], "--ip6", VICTIM["v6"], "--log-driver", "json-file", "--log-opt", "max-size=20m",
              "--log-opt", "max-file=2", "-e", f"HOME={d}", "-v", "/etc/localtime:/etc/localtime:ro",
              "-v", f"{AN.BIN / 'agc_node'}:/agc/bin/agc_node:ro", "-v", f"{d}:{d}", AN.IMAGE, *args)
    end = time.monotonic() + AN.PLAN["http_wait_s"]
    while AN.http_tip(VICTIM["v4"]) is None:
        if time.monotonic() > end:
            raise AN.Fail(f"{VICTIM['name']} did not open its HTTP port: docker logs {VICTIM['name']}")
        time.sleep(1)
    return d


def seed_log_evidence(d: Path) -> list[str]:
    """What the new node's own log says about its seeds (for the runbook, and so a reader can see which seed served it)."""
    hits: list[str] = []
    for f in sorted((d / "localnet" / "log").rglob("*.log")):
        hits += [f"{f.name}: {ln[:300]}" for ln in f.read_text(errors="replace").splitlines()
                 if "SeedStrap" in ln or "seed peer" in ln.lower()]
    keep = [h for h in hits if "Successfully fetched" in h or "Failed to dial" in h or "timed out" in h or "Added" in h or "empty peer list" in h]
    return (keep + [h for h in hits if h not in keep])[: LEG["log_lines"]]


def run_case(case: str, nodes: list[dict], seeds: list[str], hostiles: list[dict], baseline: dict | None = None) -> dict:
    miner = nodes[1]
    honest_ips = {n["v4"] for n in nodes}
    started = time.monotonic()
    d = start_victim(case, seeds)
    want = AN.mine(miner, LEG["after"])[-1]["hash"]
    dialled_max: set[str] = set()
    synced_after = None
    while time.monotonic() - started < LEG["window_s"]:
        now = outbound_of(AN.ss_of(VICTIM["name"]), honest_ips, AN.PORTS["p2p"])
        if len(now) > len(dialled_max):
            dialled_max = now
        tip = AN.http_tip(VICTIM["v4"])
        if synced_after is None and tip and tip.get("hash") == want:
            synced_after = round(time.monotonic() - started, 1)
        time.sleep(LEG["poll_s"])
    asked = {}
    for h in hostiles:
        rows = [r for r in seed_lines(h["name"]) if r.get("phase") == "asked"]
        last = rows[-1] if rows else {}
        # "used" means the new node asked it for its peer list: that is what a seed is asked
        counts = {k: last.get(k, 0) for k in ("peer_list_asks", "tip_asks", "split_asks")}
        asked[h["name"]] = counts if counts["peer_list_asks"] else None
    network_log = [ln for f in sorted((d / "localnet" / "log").rglob("network*.log")) for ln in f.read_text(errors="replace").splitlines()]
    seen = {"honest_dialled_max": len(dialled_max), "honest_dialled": sorted(dialled_max), "synced_after_s": synced_after,
            "honest_dialled_ever": sorted(dialled_ever(network_log, honest_ips, AN.PORTS["p2p"])),
            "observed_s": round(time.monotonic() - started, 1), "tip_at_end": AN.http_tip(VICTIM["v4"]), "tip_wanted": want, "hostile_asked": asked}
    verdict, why = case_verdict(case, seen, LEG["pool_min"], baseline)
    out = {"case": case, "seeds_in_order": seeds, "hostile": hostiles, "seen": seen, "verdict": verdict, "reasons": why,
           "node_log": seed_log_evidence(d)}
    AN.rm_container(VICTIM["name"])
    for h in hostiles:
        AN.rm_container(h["name"])
    AN.say(f"{case}: {verdict}: honest nodes dialled {seen['honest_dialled_max']} at once, {len(seen['honest_dialled_ever'])} ever, "
           f"synced after {synced_after} s {why}")
    return out


def main() -> int:
    ap = argparse.ArgumentParser(description=__doc__, formatter_class=argparse.RawDescriptionHelpFormatter)
    ap.add_argument("--out", type=Path, default=AN.REPO / "testnet" / "results" / "story-20-27a" / "seed-leg.json")
    ap.add_argument("--samples", type=int, default=LEG["samples"], help="samples of each case (the room's ruling: 3)")
    a = ap.parse_args()
    tool = AN.EX / "agc_hostile_peer"
    result = {"story": "20.27a", "scope": "containers on one machine, one kernel, one bridge, one operator, IPv4 p2p; seed PEERS, not DNS",
              "started": time.strftime("%Y-%m-%d %H:%M:%S %z"),
              "repo_head": AN.run(["git", "-C", AN.REPO, "rev-parse", "HEAD"], check=False).stdout.strip(),
              "uncommitted_node_files": AN.run(["git", "-C", AN.REPO, "status", "--porcelain", "--", "node"], check=False).stdout.splitlines(),
              "window_s": LEG["window_s"], "pool_min": LEG["pool_min"], "cases": []}
    code = 2
    up = False
    try:
        if not tool.exists():
            raise AN.Fail(f"{tool} is missing: build it (cd node && cargo build --release --no-default-features -p agc_node --example agc_hostile_peer)")
        AN.cmd_up(argparse.Namespace(nodes=LEG["nodes"], force=False))      # tears itself down if it fails
        up = True
        nodes = AN.read_record()["node"]
        AN.mine(nodes[0], LEG["history"])
        AN.single_tip(nodes, AN.PLAN["peers_wait_s"])
        addrs = AN.hostile_addresses(3)
        silent_pk, _ = init_identity(AN.RUN / "seedleg-silent")
        silent = f"{silent_pk}::/ip4/{SILENT_V4}/tcp/{AN.PORTS['p2p']}"
        honest = f"{nodes[0]['pk']}::/ip4/{nodes[0]['v4']}/tcp/{AN.PORTS['p2p']}"
        for k in range(1, a.samples + 1):
            AN.say(f"sample {k} of {a.samples}")
            base = run_case("baseline", nodes, [silent, honest], [])
            base["sample"] = k
            result["cases"].append(base)
            h = [start_hostile(addrs[0], nodes[0], junk=False)]
            main_case = run_case("main", nodes, [h[0]["seed"], silent, honest], h, base["seen"])
            main_case["sample"] = k
            result["cases"].append(main_case)
            h = [start_hostile(addr, nodes[0], junk=(i == 1)) for i, addr in enumerate(addrs)]
            control = run_case("control", nodes, [x["seed"] for x in h], h)
            control["sample"] = k
            result["cases"].append(control)
        words = [c["verdict"] for c in result["cases"]]
        base_failed = any(c["case"] == "baseline" and c["verdict"] != "green" for c in result["cases"])
        if base_failed:
            result["inconclusive"] = "a baseline sample failed (a) or (b): the leg is inconclusive, not green (the room's ruling)"
        code = 2 if ("invalid" in words or base_failed) else (1 if "red" in words else 0)
    except Exception as e:      # noqa: BLE001. A leg that broke did not run: never a pass, and never read as a red
        result["not_run"] = f"{type(e).__name__}: {e}"
        AN.say(f"the leg did not run: {result['not_run']}")
    finally:
        if up:
            try:
                AN.cmd_down(argparse.Namespace())
                result["teardown"] = "no agc-addr-* object left"
            except AN.Fail as e:
                result["teardown"] = str(e)
                code = 2
    a.out.parent.mkdir(parents=True, exist_ok=True)
    a.out.write_text(json.dumps(result, indent=1) + "\n")
    AN.say(f"wrote {a.out}")
    return code


if __name__ == "__main__":
    sys.exit(main())
