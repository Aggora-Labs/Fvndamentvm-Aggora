#!/usr/bin/env python3
"""The five serving attacks and the serve drain, from real, distinct addresses, each with a check that must turn red when its defence is taken out.

  python3 testnet/scripts/serving_attacks.py                    the whole server run, unattended: build, check the machine, every leg, one record
  python3 testnet/scripts/serving_attacks.py --plan             what would run, and an ESTIMATE of the time of each leg; starts nothing
  python3 testnet/scripts/serving_attacks.py --check-machine    only the questions to this machine's docker (needs the builds); a minute
  options: --leg NAME, or --leg NAME/CASE for one case of it with its red controls (repeat it), --no-build (use the builds there are), --work DIR, --record FILE

Every node is a container with an address of its own (`addr_net.py`). The attacker is one container that holds many addresses, in one network (an IPv4 /16,
as the node counts them) or in several. Only the target runs a patched node, and only in a red control (`serving_builds.py`).

Which peers a node has CHOSEN matters to the serve drain: for them it keeps 4 of its 16 places for serving a sync. They are the peers its operator named
(`pinned_peers`, `force_sync_peers`), those it dialled that are in its tried table (a feeler's dial was answered, or they were there at the last start), and
those with standing (a block of theirs was applied). A peer it has only dialled is NOT one of them, on purpose: addresses come from other peers, so anybody
could get himself dialled. So the newcomer of that case is pinned at the target, and a second reading shows the same newcomer, dialled and not pinned, refused.

A check reads the target's defence as `held`, `broken` or `unread`. On the node as it is, `held` is a pass, `broken` a fail and `unread` invalid. Then the same
attack runs against a node without that defence: a check that does not read `broken` there makes the leg invalid, since it could not have failed. A leg is
`pass`, `fail`, `invalid` or `not run`. Exit status: 0 every leg asked for passed, 1 one did not, 2 nothing was started (the machine is busy, too small, or not
clean). Whatever happens, the containers, the network and the consoles are removed. LocalNet only, `[CANDIDATE]`; a pass says nothing beyond its check.
"""
from __future__ import annotations

import argparse
import getpass
import ipaddress
import json
import os
import re
import shlex
import shutil
import signal
import socket
import subprocess
import sys
import threading
import time
from pathlib import Path

HERE = Path(__file__).resolve().parent
REPO = HERE.parents[1]
sys.path.insert(0, str(HERE))
import addr_net as AN  # noqa: E402
import addr_second_ip as S2  # noqa: E402
import agcnet as A  # noqa: E402
import attack_matrix as M  # noqa: E402
import gate_chain_external as GX  # noqa: E402
import serving_builds as B  # noqa: E402
import two_host_session as TH  # noqa: E402

PASS, FAIL, INVALID, NOT_RUN = "pass", "fail", "invalid", "not run"
HELD, BROKEN, UNREAD = "held", "broken", "unread"

CFG = {"prefix": 40, "honest_blocks": 5, "donor_blocks": 20, "near_chain": 1480, "long_chain": 1500,
       "donor": 1, "honest": 2, "target": 9,      # indexes of the address plan: 10.241, 10.242 and 10.244
       "attack_networks": (240, 243, 245, 246),      # the second byte of the networks no node of these runs is in
       "press_s": 130, "short_press_s": 20, "long_press_s": 240, "setup_max_s": 15, "newcomer_setup_max_s": 30, "min_link_share": 0.9, "sample_s": 0.5,
       "arm_wait_s": 600, "end_wait_s": 120, "tip_wait_s": 120, "status_wait_s": 90, "alone_wait_s": 120,
       "late_probe_after_s": 15, "min_cores": 8, "min_total_gb": 16, "need_free_mb": 8000, "disk_build_gb": 20, "disk_gb": 5, "tool_mb": 2048,
       "tool_pids": 2048, "beside": 7, "epoch_blocks": 10, "wait_cap_s": 300}
COIN = 10**9      # atomic units per AGC; the minimum award is 1 AGC
SIG, ED = 7_920, 64      # a hybrid signature: Ed25519 (64 B) then SLH-DSA-SHA2-128s, at the END of an item's wire (`mechanisms.md` section 1.5)
CREDIT_WARMUP = 6      # valid items a credit sender may offer before the flood to earn credit (matches the tool's CREDIT_WARMUP_TRIES)
# Stage actions are not flooded here: a valid one must reference an award already applied on the target, and this leg's target starts from a fixed prefix
# chain that holds none; the broken-signature flood uses awards, whose full check a stage action shares.
STAGE_ACTION_NOTE = "not flooded: a valid stage action references an award already applied on the target, which this leg's target does not hold"
WORK = Path.home() / "scratch-tmp" / "agc-addr" / "serving"
CONSOLES = ("agc-serving-target", "agc-serving-honest")
TOOL = f"{AN.PREFIX}hostile0"
PROBE = {"j": -1, "name": f"{AN.PREFIX}probe", "v4": "10.242.0.77", "v6": "fd20:7a02::4d"}      # the honest node's network, which no attacker is in


def sources(*groups: tuple[int, int, int]) -> list[str]:
    """`(second byte, addresses, identities)`: the identities of one network side by side, spread over its addresses."""
    return [f"10.{net}.9.{10 + i % addresses}" for net, addresses, ids in groups for i in range(ids)]


def _gate(leg: str, script: str, one: list, many: list, hold: bool = False, **more) -> list[dict]:
    base = {"leg": leg, "tool": ["addr-gate", "--press", script], "headers": 20, "donor": True, "minutes": 5}
    return [{**base, "variant": "one-network", "sources": one, "honest": "Inbound", "checks": ["spacing", "delivery", *(["hold"] if hold else [])],
             "reds": {"gate-no-range-turn": ["spacing", "delivery"], **({"gate-no-pace": ["hold"]} if hold else {})}},
            {**base, "variant": "many-networks", "sources": many, "honest": "Outbound", "checks": ["spacing", "delivery"],
             "reds": {"gate-no-range-turn": ["spacing"], "gate-no-dialled-place": ["delivery"]}, **more}]


FOUR = CFG["attack_networks"]
# `honest` is the honest connection's direction at the target: Outbound = the target dialled it, Inbound = it is a stranger from a network of its own.
VARIANTS = [
    {"leg": "push-squat", "variant": "one-network", "tool": ["addr-push"], "headers": 2, "donor": True, "sources": sources((245, 4, 8)), "honest": "Outbound",
     "checks": ["pushes"], "reds": {"push-no-network-budget": ["pushes"]}, "minutes": 4},
    {"leg": "push-squat", "variant": "many-networks", "tool": ["addr-push"], "headers": 2, "donor": True, "sources": sources(*((n, 2, 2) for n in FOUR)),
     "honest": "Outbound", "checks": ["pushes"], "reds": {"push-no-network-budget": ["pushes"]}, "minutes": 4},
    *_gate("tip-flood", "tip-flood", sources((245, 4, 12)), sources(*((n, 2, 3) for n in (*FOUR, 247))),      # five: four holds of 15 s would only just fill the minute
           press="long_press_s", minutes=7),      # the fifth network has its second turn after about two and a half minutes
    *_gate("junk-pieces", "junk-pieces", sources((245, 4, 8)), sources(*((n, 2, 2) for n in FOUR)), hold=True,
           press="long_press_s", minutes=7),      # a hold is about 40 s here, so the second turn of the fourth network comes late
    {"leg": "header-replay", "variant": "one-network", "tool": ["addr-gate", "--press", "header-replay"], "headers": 20, "donor": True, "sources": sources((245, 4, 8)),
     "honest": "Inbound", "checks": ["spacing"], "reds": {"gate-no-range-turn": ["spacing"]}, "minutes": 5},
    {"leg": "header-replay", "variant": "standing", "tool": ["addr-standing"], "headers": 20, "donor": True, "sources": sources(*((n, 1, 1) for n in FOUR)),
     "fill": sources(*((n, 3, 3) for n in (240, 241, 243, 245, 246, 247))), "honest": None, "checks": ["standing"], "reds": {"standing-for-headers": ["standing"]},
     "minutes": 4},
    *_gate("gate-chain", "gate-chain", sources((245, 4, 12)), sources(*((n, 2, 4) for n in FOUR)), press="long_press_s", minutes=7),
    {"leg": "serve-drain", "variant": "one-network", "tool": ["addr-drain"], "donor": False, "sources": sources((245, 3, 12)), "honest": None, "checks": ["share"],
     "reds": {"serve-no-network-share": ["share"]}, "minutes": 2, "press": "short_press_s"},
    # one network takes the six places open to any network, six more networks take one each: then all twelve are taken
    {"leg": "serve-drain", "variant": "seven-networks", "tool": ["addr-drain"], "donor": False, "honest": "Outbound",
     "sources": sources((240, 2, 6), *((n, 1, 1) for n in (241, 243, 244, 245, 246, 247))), "checks": ["chosen", "idle"],
     "contrast": "not_chosen", "reds": {"serve-no-chosen-share": ["chosen"], "serve-no-idle-limit": ["idle"]}, "minutes": 3},
]
LEGS = list(dict.fromkeys(v["leg"] for v in VARIANTS))
CASES = [f"{v['leg']}/{v['variant']}" for v in VARIANTS]
CONTROLS = {"block-dialled": "Outbound", "block-stranger": "Inbound", "newcomer": "Outbound"}      # the same honest peer, no attack
MINUTES = {"build": 60, "other": 10, "control": 2}

# ---------------------------------------------------------------------------------------------------------------------------------------------
# the two MEASURING legs: they state no pass or fail, only numbers and the word `measured` (or `invalid` when the attack did not hold what it says).
# They are kept apart from VARIANTS, which the red-control judging is built around; a measure has no red control.
# ---------------------------------------------------------------------------------------------------------------------------------------------
# The networks a measure's attackers come from. The node's nets are 240-244 (donor 241, honest 242, target 244); 245-247 hold no node. This pool leaves the
# honest net (242) and the target's (244) free, and puts 241 (the donor's /16) last, so only the largest K reaches into it.
MEASURE_POOL = (240, 243, 245, 246, 247, 241)
MEASURE = [
    {"leg": "strangers-wait", "kind": "wait", "ks": [0, 1, 2, 4, 6], "beside_k": 4, "connections": 3, "cap_s": 300, "per_network": 6,
     "tool": ["addr-gate", "--press", "tip-flood"], "headers": 20, "minutes": 120},
    {"leg": "item-flood", "kind": "flood", "ks": [0, 1, 2, 4], "per_network": 4, "press_s": 180, "honest_every_ms": 20_000, "city": 7, "broken_city": 11,
     "minutes": 25},
]
MEASURE_LEGS = [m["leg"] for m in MEASURE]


def measure(leg: str) -> dict:
    return next(m for m in MEASURE if m["leg"] == leg)


def measure_networks(k: int) -> list[int]:
    """PURE. The K networks the attackers of a measure come from, K at most the pool."""
    if k > len(MEASURE_POOL):
        raise AN.Fail(f"K={k} needs more networks than the pool has ({len(MEASURE_POOL)})")
    return list(MEASURE_POOL[:k])


def wait_stats(values: list, cap: float) -> dict:
    """PURE. Minimum, median and maximum of the times in `values` (seconds); a `None` reading is one that did not arrive within `cap`, and sorts as `cap`.
    `not_served` counts those. The median is of all readings, a `None` counted as `cap`."""
    served = sorted(v for v in values if v is not None)
    ranked = sorted(cap if v is None else v for v in values)
    if not ranked:
        return {"readings": 0, "served": 0, "not_served": 0, "min_s": None, "median_s": None, "max_s": None, "cap_s": cap}
    mid = len(ranked) // 2
    median = ranked[mid] if len(ranked) % 2 else (ranked[mid - 1] + ranked[mid]) / 2
    return {"readings": len(values), "served": len(served), "not_served": sum(v is None for v in values),
            "min_s": served[0] if served else None, "median_s": round(median, 1), "max_s": (served[-1] if len(served) == len(values) else cap),
            "cap_s": cap}


def flood_summary(tool: dict) -> dict:
    """PURE. The raw counts of one item flood: what the attackers offered and in which bucket the node put it, and how each honest sender fared."""
    attackers = tool.get("attackers") or []
    totals: dict = {}
    for a in attackers:
        for bucket, count in (a.get("buckets") or {}).items():
            totals[bucket] = totals.get(bucket, 0) + count
    honest = [{"ip": h.get("ip"), "role": h.get("role"), "offered": h.get("offered"), "accepted": h.get("accepted"),
               "first_accept_s": h.get("first_accept_s")} for h in (tool.get("honest") or [])]
    return {"attacker_addresses": len(attackers), "attacker_offered": sum(a.get("offered", 0) for a in attackers), "attacker_buckets": totals,
            "honest": honest, "honest_accepted": sum(h.get("accepted") or 0 for h in honest)}


def flood_held(tool: dict) -> list[str]:
    """PURE. Why the flood was NOT the one described (empty: it held). It must have armed, been pressed, and the node must have answered the attackers' broken
    items by CHECKING and refusing them (a verdict) or by a spent budget (busy_*): an accepted broken item, or no broken item answered at all, is invalid."""
    if tool.get("armed") is not True:
        return [f"the flood did not arm: {tool.get('why') or 'the tool reported nothing'}"]
    s = flood_summary(tool)
    b = s["attacker_buckets"]
    bad = []
    if not s["attacker_offered"]:
        bad.append("no attacker offered an item")
    if b.get("accepted"):
        bad.append(f"the node ACCEPTED {b['accepted']} broken item(s): the broken half was not caught")
    answered = b.get("refused", 0) + sum(v for k, v in b.items() if k.startswith("busy_"))
    if not answered:
        bad.append("the node answered no broken item with a verdict or a spent budget")
    return bad


def measure_word(held: list[str]) -> str:
    """PURE. `measured` when the attack held what it says, else `invalid`."""
    return INVALID if held else "measured"


def flood_held_for(obs: dict, k: int) -> list[str]:
    """PURE. Why one item-flood reading is NOT a measurement (empty: it is). A run that errored or whose target stopped is never a measurement; for K > 0 the
    flood itself must also have held ([`flood_held`])."""
    return (([f"the run errored: {obs['error']}"] if obs.get("error") else [])
            + (["the target's program ended during the flood"] if obs.get("target_stopped") else [])
            + (flood_held(obs.get("tool") or {}) if k else []))


# ---------------------------------------------------------------------------------------------------------------------------------------------
# the node's own numbers, and the bounds built from them
# ---------------------------------------------------------------------------------------------------------------------------------------------
def node_numbers() -> dict:
    gate, poll, slots = (M.SOURCES[k].read_text() for k in ("gate", "poll", "slots"))
    out = {n: M.source_seconds(text, n) for text, names in ((gate, ("SYNC_SLACK", "PER_BLOCK_BUDGET", "ZERO_WORK_LIMIT", "STRANGER_RANGE_INTERVAL")),
                                                            (poll, ("TIP_TIMEOUT", "POLL_INTERVAL", "REQUEST_DEADLINE")),
                                                            (slots, ("STREAM_IDLE_LIMIT", "FREE_PUSH_WINDOW"))) for n in names}
    budget = re.search(r"pub const FREE_PUSHES_PER_RANGE: u32 = (\d+);", slots)
    if not budget:
        raise AN.Fail("the node's push budget is no longer written as this tool reads it")
    out["FREE_PUSHES_PER_RANGE"] = int(budget[1])
    out["stranger_places"] = M.node_numbers()["stranger_places"]
    out["open_places"] = out["stranger_places"] // 2      # `ServingBudget::open_places`
    return out


def hold_bound(leg: str, n: dict) -> float:
    """PURE. The longest one hostile identity may hold the sync gate in this attack."""
    if leg == "tip-flood":      # it verifies nothing
        return n["ZERO_WORK_LIMIT"]
    # no whole block: one step of the pace after the slack, seen at the next check or the next piece (a second under one step apart)
    return n["SYNC_SLACK"] + n["PER_BLOCK_BUDGET"] + n["POLL_INTERVAL"] + n["PER_BLOCK_BUDGET"] - 1


def delivery_bound(leg: str, n: dict) -> float:
    """PURE. From the honest connection to the honest tip: one hostile hold, a stranger's first wait (half a poll), two polls, one tip answer, and the
    ceiling of the honest sync itself."""
    return hold_bound(leg, n) + n["POLL_INTERVAL"] / 2 + 2 * n["POLL_INTERVAL"] + n["TIP_TIMEOUT"] + n["PER_BLOCK_BUDGET"] * CFG["honest_blocks"] + n["SYNC_SLACK"]


def press_seconds(v: dict, n: dict) -> int:
    """PURE. Long enough for two turns of one network, and to watch the honest block past its bound."""
    if "press" in v:
        return CFG[v["press"]]
    return int(max(CFG["press_s"], delivery_bound(v["leg"], n) + CFG["setup_max_s"] + 5 if "delivery" in v["checks"] else 0))


def network_of(ip: str) -> str:
    return str(ipaddress.ip_network(f"{ip}/16", strict=False))


# ---------------------------------------------------------------------------------------------------------------------------------------------
# the judges: PURE. (word, why) from one run's readings
# ---------------------------------------------------------------------------------------------------------------------------------------------
def spacing(obs: dict, v: dict, n: dict, _alone: dict) -> tuple[str, str]:
    """Strangers of one network get one turn at the gate each interval. A turn's start is seen up to a poll late, so that much is allowed."""
    least, by = n["STRANGER_RANGE_INTERVAL"] - n["POLL_INTERVAL"], {}
    for t in obs["tool"].get("turns", []):
        by.setdefault(network_of(t["ip"]), []).append(t["at_s"])
    gaps = {net: min(b - a for a, b in zip(sorted(at), sorted(at)[1:])) for net, at in by.items() if len(at) > 1}
    if gaps and min(gaps.values()) < least:
        return BROKEN, f"two turns of one network {min(gaps.values()):.1f} s apart, under {least} s"
    missing = {network_of(ip) for ip in v["sources"]} - set(gaps)
    if missing:
        return UNREAD, f"fewer than two turns of {', '.join(sorted(missing))}: the limit was not reached"
    return HELD, f"turns of one network at least {min(gaps.values()):.1f} s apart in {len(gaps)} network(s)"


def hold(obs: dict, v: dict, n: dict, _alone: dict) -> tuple[str, str]:
    bound, holds = hold_bound(v["leg"], n) + 1, obs["tool"].get("junk_holds", [])      # a second for the two clocks
    longest = max((h["held_s"] for h in holds), default=0)
    if longest > bound:
        return BROKEN, f"one identity held a block open for {longest:.1f} s, over {bound} s"
    if not any(not h["open"] for h in holds) or not obs["tool"].get("junk_pieces"):
        return UNREAD, "no junk transfer was seen from its start to its end"
    return HELD, f"the longest of {len(holds)} junk transfers was {longest:.1f} s, bound {bound} s"


def link_problem(obs: dict, v: dict, limit: str = "setup_max_s") -> str | None:
    """Why the honest connection says nothing of the defence (None: it stood)."""
    h = obs.get("honest") or {}
    if h.get("connected_after_s") is None:
        return "the honest peer was never connected"
    if h["connected_after_s"] > CFG[limit]:
        return f"the honest connection took {h['connected_after_s']} s to open, over {CFG[limit]} s"
    if h["directions"] != [v["honest"]]:
        return f"the honest connection was {h['directions']} at the target, {v['honest']} wanted"
    if h["up_share"] < CFG["min_link_share"]:
        return f"the honest connection was up {h['up_share']:.0%} of the time"
    return None


def late_or_not(obs: dict, bound: float, what: str) -> tuple[str, str]:
    got, watched = obs["honest"]["delivered_s"], obs["honest"]["watched_s"]
    if got is not None:
        return (HELD if got <= bound else BROKEN), f"{what} {got} s after the connection, bound {bound:g} s"
    if watched < bound:
        return UNREAD, f"{what} was watched for {watched} s only, the bound is {bound:g} s"
    return BROKEN, f"{what}: not in {watched} s, bound {bound:g} s"


def delivery(obs: dict, v: dict, n: dict, alone: dict) -> tuple[str, str]:
    bound, free = delivery_bound(v["leg"], n), alone.get("block-dialled" if v["honest"] == "Outbound" else "block-stranger")
    if free is None or free > bound - hold_bound(v["leg"], n):
        return UNREAD, f"with no attack the honest block took {free} s: there is nothing to compare with"
    why = link_problem(obs, v)
    return (UNREAD, why) if why else late_or_not(obs, bound, "the honest tip came")


def pushes(obs: dict, v: dict, n: dict, _alone: dict) -> tuple[str, str]:
    """A window opens at a network's first charged push, so in `s` seconds a network can meet at most `s / window + 1` of them."""
    windows = int(obs["tool"].get("from_first_push_s", 0) // n["FREE_PUSH_WINDOW"]) + 1
    limit, by = n["FREE_PUSHES_PER_RANGE"] * windows, {}
    for p in obs["tool"].get("pushers", []):
        net = by.setdefault(network_of(p["ip"]), {"judged": 0, "network_spent": 0})
        for k in net:
            net[k] += p[k]
    most = max((x["judged"] for x in by.values()), default=0)
    if most > limit:
        return BROKEN, f"{most} pushes of one network were judged, over {limit} ({windows} windows)"
    idle = [net for net in {network_of(ip) for ip in v["sources"]} if not by.get(net, {}).get("network_spent")]
    if idle:
        return UNREAD, f"{', '.join(sorted(idle))} never spent its window: the limit was not reached"
    return HELD, f"at most {most} pushes of one network were judged, limit {limit}; {sum(x['network_spent'] for x in by.values())} were turned away unread"


def standing(obs: dict, _v: dict, _n: dict, _alone: dict) -> tuple[str, str]:
    t = obs["tool"]
    if not (t.get("stranger_before_the_fill") or {}).get("session"):
        return UNREAD, "the fresh stranger got no session before the places were filled either"
    for who in ("stranger", "stranger_at_the_end", "silent"):
        if t[who]["session"] or not t[who].get("limit"):
            return UNREAD, f"{who}: not refused by the session limit, so the strangers' sessions were not all taken"
    # One that is served shows the defence gone, even if others never had a turn: where replayed headers buy standing, the first to have it goes before them.
    served = [r["ip"] for r in t["replayers"] if r["session"] and r["turns"] and r["headers_served"]]
    if not served and (not t["replayers"] or any(not r["turns"] or not r["headers_served"] for r in t["replayers"])):
        return UNREAD, "the headers of a replayer were never taken"
    if served:
        return BROKEN, f"{len(served)} of {len(t['replayers'])} identities that only replayed headers were served where a stranger was refused"
    if any(not r.get("limit") for r in t["replayers"]):
        return UNREAD, "a replayer was refused for another reason than the session limit"
    return HELD, f"{len(t['replayers'])} identities that only replayed headers were refused as strangers are, with {t['filler_sessions']} sessions held"


def refused_for_want_of_a_place(p: dict) -> bool:
    return not p["served"] and "serving budget" in (p.get("error") or "")


def share(obs: dict, _v: dict, n: dict, _alone: dict) -> tuple[str, str]:
    streams = obs["tool"].get("streams", [])
    served, turned_away = sum(s["served"] for s in streams), sum(refused_for_want_of_a_place(s) for s in streams)
    if not served or not obs.get("probes"):
        return UNREAD, "no hostile stream was served, or nobody probed"
    probe = obs["probes"][0]
    if not probe["served"] and not refused_for_want_of_a_place(probe):
        return UNREAD, f"the probe failed for another reason: {probe.get('error')}"
    if served > n["open_places"] or not probe["served"]:
        return BROKEN, f"one network held {served} places (its share is {n['open_places']}); a stranger of another network was {'served' if probe['served'] else 'refused'}"
    if not turned_away:
        return UNREAD, f"one network held {served} places and was never turned away: the limit was not reached"
    return HELD, f"one network held {served} places, {turned_away} more were turned away, and a stranger of another network was served"


def places_taken(obs: dict, n: dict) -> str | None:
    """Why the strangers' places were not shown to be all taken (None: they were)."""
    served = sum(s["served"] for s in obs["tool"].get("streams", []))
    early = obs.get("probes") or []
    if served < n["stranger_places"]:
        return f"{served} of {n['stranger_places']} places were taken"
    if not early or not refused_for_want_of_a_place(early[0]):
        return "a fresh stranger was not refused for want of a place at the start"
    return None


def newcomer_reading(obs: dict, v: dict, n: dict, alone: dict, pinned: bool) -> tuple[str, str]:
    """Was the newcomer served in time, while every place open to strangers was taken? `held` = yes, `broken` = no."""
    free = alone.get("newcomer")
    bound = None if free is None else round(2 * free + 5, 1)
    # past this the idle limit has emptied the places, and everybody is served
    if bound is None or bound > n["STREAM_IDLE_LIMIT"] - 2 * CFG["setup_max_s"]:
        return UNREAD, f"with no attack the newcomer's first block took {free} s: there is nothing to compare with"
    why = places_taken(obs, n) or link_problem(obs, v, "newcomer_setup_max_s")
    if not why and obs["pinned"] is not pinned:
        why = f"the newcomer was {'pinned' if obs['pinned'] else 'not pinned'} at the target: this reading needs the other"
    if not why and obs["honest"]["connected_at_s"] + bound > n["STREAM_IDLE_LIMIT"] - 5:      # the first stream was open a few seconds before the clock started
        why = f"the newcomer connected {obs['honest']['connected_at_s']} s into the attack: the idle limit frees the places before its bound"
    if why:
        return UNREAD, why
    word, text = late_or_not(obs, bound, f"the first block of a newcomer {'pinned' if pinned else 'dialled and not pinned'} at the target came")
    return word, f"{text}; refused {obs['honest']['refusals']} time(s) for want of a place"


def chosen(obs: dict, v: dict, n: dict, alone: dict) -> tuple[str, str]:
    """A peer the node chose (the operator pinned it) is served from the places kept back."""
    return newcomer_reading(obs, v, n, alone, True)


def not_chosen(obs: dict, v: dict, n: dict, alone: dict) -> tuple[str, str]:
    """The second reading, on the same node: a peer that is only dialled is not chosen, and waits with the strangers. If it is served in time as well, the places
    were not full for it, and `chosen` shows nothing of the places kept back."""
    word, text = newcomer_reading(obs, v, n, alone, False)
    if word == UNREAD:
        return word, text
    if word == HELD:
        return BROKEN, text
    return (HELD, text) if obs["honest"]["refusals"] else (UNREAD, f"{text}: it was late for another reason")


def idle(obs: dict, _v: dict, n: dict, _alone: dict) -> tuple[str, str]:
    why = places_taken(obs, n)
    if why:
        return UNREAD, why
    late = [p for p in obs["probes"][1:] if p["at_s"] >= n["STREAM_IDLE_LIMIT"] + CFG["late_probe_after_s"]]
    if not late:
        return UNREAD, "nobody probed after the idle limit"
    if late[0]["served"]:
        return HELD, f"a fresh stranger was refused at the start and served after {late[0]['at_s']} s, the attackers still connected"
    if not refused_for_want_of_a_place(late[0]):
        return UNREAD, f"the late probe failed for another reason: {late[0].get('error')}"
    return BROKEN, f"a fresh stranger was still refused after {late[0]['at_s']} s, over the idle limit of {n['STREAM_IDLE_LIMIT']} s"


JUDGES = {f.__name__: f for f in (spacing, delivery, hold, pushes, standing, share, chosen, not_chosen, idle)}


def attack_problems(obs: dict, v: dict, press_s: float) -> list[str]:
    """PURE. Why the attack was not the one described (empty: it was armed, pressed, and the target saw it come from its addresses)."""
    t = obs.get("tool") or {}
    if t.get("armed") is not True:
        return [f"the attack did not arm: {t.get('why') or obs.get('error') or 'the tool reported nothing'}"]
    bad = []
    if "pressed_s" in t and t["pressed_s"] < press_s:
        bad.append(f"the attack was pressed for {t['pressed_s']:.0f} s of {press_s}")
    held = {s["ip"] for s in t["streams"] if s["served"]} if "streams" in t else set(v["sources"])
    unseen = held - set(obs.get("hostile_seen", []))
    if unseen:
        bad.append(f"the target never saw {len(unseen)} of {len(held)} hostile addresses: {', '.join(sorted(unseen)[:3])}")
    if obs.get("dialled_hostile"):
        bad.append(f"the target dialled a hostile address ({obs['dialled_hostile'][0]}): that identity was no stranger")
    if t.get("connected_at_the_end") == 0:
        bad.append("no hostile identity was connected at the end")
    return bad


def judge_run(obs: dict, v: dict, checks: list[str], press_s: float, n: dict, alone: dict) -> dict:
    """PURE. `{check: {reading, why}}` of one run."""
    bad = attack_problems(obs, v, press_s)
    out = {}
    for c in checks:
        try:
            word, why = (UNREAD, "; ".join(bad)) if bad else JUDGES[c](obs, v, n, alone)
        except (KeyError, TypeError, IndexError) as e:      # a report without a field says nothing
            word, why = UNREAD, f"the report could not be read ({type(e).__name__}: {e})"
        out[c] = {"reading": word, "why": why}
    return out


def honest_harm(obs: dict) -> list[str]:
    """PURE. What no attack may cause, whatever the checks read."""
    bad = ["the target's program ended during the attack"] if obs.get("target_stopped") else []
    s = (obs.get("honest") or {}).get("standing") or {}
    return bad + [f"the target {word} the honest peer" for key, word in (("ban_lines", "banned"), ("box_lines", "set aside")) if s.get(key)]


def judge_variant(v: dict, main: dict, harm: list[str], reds: dict, second: dict | None = None) -> dict:
    """PURE. `main`, `second` (the reading `contrast` names, None if it did not run) and each of `reds` (`{patch: readings}`) as `judge_run` gives them."""
    broken = [f"{c}: {r['why']}" for c, r in main.items() if r["reading"] == BROKEN] + harm
    if broken:
        return {"verdict": FAIL, "reasons": broken}
    unread = [f"{c}: {r['why']}" for c, r in main.items() if r["reading"] != HELD]
    if unread or not main:
        return {"verdict": INVALID, "reasons": unread or ["nothing was checked"]}
    if "contrast" in v:
        other = (second or {}).get(v["contrast"])
        if other is None:
            return {"verdict": NOT_RUN, "reasons": [f"the second reading {v['contrast']} did not run"]}
        if other["reading"] != HELD:
            return {"verdict": INVALID, "reasons": [f"the second reading {v['contrast']} was {other['reading']}: {other['why']}"]}
    missing = [p for p in v["reds"] if reds.get(p) is None]
    if missing:
        return {"verdict": NOT_RUN, "reasons": [f"the control {p} did not run, so nothing shows that the check can fail" for p in missing]}
    blind = [f"{c} read {reds[p][c]['reading']} on the node without its defence ({p}): {reds[p][c]['why']}" for p, cs in v["reds"].items() for c in cs
             if reds[p][c]["reading"] != BROKEN]
    if blind:
        return {"verdict": INVALID, "reasons": blind}
    return {"verdict": PASS, "reasons": [f"{c}: {r['why']}" for c, r in {**main, **(second or {})}.items()]}


def worst(words: list[str]) -> str:
    """PURE. A leg is as good as its worst part, and no parts are `not run`."""
    return next((w for w in (FAIL, INVALID, NOT_RUN) if w in words), PASS if words else NOT_RUN)


# ---------------------------------------------------------------------------------------------------------------------------------------------
# one run on one fresh network
# ---------------------------------------------------------------------------------------------------------------------------------------------
class Tool:
    """The hostile container. Its lines are read on a thread; its own words go to a log."""

    def __init__(self, argv: list[str], log: Path) -> None:
        self.err = log.open("w")
        self.proc = subprocess.Popen(argv, stdin=subprocess.DEVNULL, stdout=subprocess.PIPE, stderr=self.err, text=True)
        self.lines: list[dict] = []
        self.thread = threading.Thread(target=self._read, daemon=True)
        self.thread.start()

    def _read(self) -> None:
        for ln in self.proc.stdout:
            try:
                got = json.loads(ln)
            except ValueError:
                continue
            if isinstance(got, dict):
                self.lines.append(got)

    def first(self, timeout: float) -> dict:
        end = time.monotonic() + timeout
        while not self.lines and self.thread.is_alive() and time.monotonic() < end:
            time.sleep(0.05)
        return self.lines[0] if self.lines else {}

    def last(self, timeout: float) -> dict:
        self.thread.join(timeout)
        done = [x for x in self.lines if "phase" not in x]
        return done[-1] if done else {}

    def close(self) -> None:
        AN.rm_container(TOOL)
        try:
            self.proc.wait(timeout=30)
        except subprocess.TimeoutExpired:
            self.proc.kill()
        self.err.close()


def tool_command(v: dict, target: dict, donor: dict | None, press_s: int) -> list[str]:
    h = AN.hostile_addresses(1)[0]
    sub = [*v["tool"][:1], *(x for ip in v["sources"] for x in ("--source", ip)), "--press-secs", str(press_s), *v["tool"][1:]]
    if donor:
        sub += ["--donor-pubkey", donor["pk"], "--donor-addr", f"/ip4/{donor['v4']}/tcp/{AN.PORTS['p2p']}", "--fork-height", str(CFG["prefix"]),
                "--headers", str(v["headers"])]
    if "fill" in v:
        sub += [*(x for ip in v["fill"] for x in ("--fill", ip)), "--probe", PROBE["v4"]]
    args = S2.docker_args(h, TOOL)
    for flag, value in (("--memory", f"{CFG['tool_mb']}m"), ("--pids-limit", str(CFG["tool_pids"]))):
        args[args.index(flag) + 1] = value
    held = sorted({*v["sources"], *v.get("fill", []), *([PROBE["v4"]] if "fill" in v else [])})
    return ["docker", *args, *S2.with_ips(held, AN.tool_argv(target, h, sub))]


def probe_stream(target: dict) -> dict:
    """One fresh stranger from the honest network asks for one header."""
    r = AN.run(["docker", *AN.hostile_docker_args(PROBE, PROBE["name"]), *AN.tool_argv(target, PROBE, ["stream-probe", "--tries", "1"])], check=False, timeout=60)
    if r.returncode != 0:
        return {"served": False, "error": f"the probe program ended with status {r.returncode}"}
    got = (AN.parse_tool_json(r.stdout).get("results") or [{}])[0]
    return {"served": bool(got.get("opened") and got.get("first_item_within_5s")), "error": got.get("error") or got.get("first_item")}


def directions(conns: list, ip: str) -> set[str]:
    """PURE. How the target is connected to `ip`: Inbound = at the target's own p2p port."""
    return {"Inbound" if c[1] == AN.PORTS["p2p"] else "Outbound" for c in conns if c[2] == ip and AN.PORTS["p2p"] in (c[1], c[3])}


def dialled_hostile(conns: list, hostile: set[str]) -> list[str]:
    """PURE. Hostile addresses the target dialled: a connection that is not at the target's own p2p port."""
    return sorted({c[2] for c in conns if c[2] in hostile and c[1] != AN.PORTS["p2p"]})


def running(name: str) -> bool:
    return AN.docker("inspect", "--type", "container", name, "--format", "{{.State.Running}}", check=False).stdout.strip() == "true"


def height(ip: str) -> int:
    return (AN.http_tip(ip) or {}).get("height") or 0


class Watch:
    """The target as docker's `ss` shows it, and the honest delivery, read together in one loop."""

    def __init__(self, target: dict, honest: dict | None, delivered, hostile: set[str]) -> None:
        self.target, self.honest, self.delivered, self.hostile = target, honest, delivered, hostile
        self.seen: set[str] = set()
        self.dialled: set[str] = set()
        self.ways: set[str] = set()
        self.dial_at = self.up_at = self.done_at = self.last = None
        self.up = self.looks = 0

    def look(self) -> None:
        now, conns = time.monotonic(), AN.ss_of(self.target["name"], established=True)
        self.last = now
        self.seen |= {c[2] for c in conns} & self.hostile
        self.dialled |= set(dialled_hostile(conns, self.hostile))
        if not self.honest or self.dial_at is None:
            return
        ways = directions(conns, self.honest["v4"])
        self.ways |= ways
        if ways and self.up_at is None:
            self.up_at = now
        if self.up_at is not None and self.done_at is None:
            self.looks += 1
            self.up += bool(ways)
            if self.delivered():
                self.done_at = time.monotonic()

    def until(self, end: float, stop=lambda: False) -> None:
        while time.monotonic() < end and not stop():
            self.look()
            time.sleep(CFG["sample_s"])

    def honest_reading(self) -> dict:
        if self.dial_at is None or self.up_at is None:
            return {"connected_after_s": None, "directions": [], "up_share": 0.0, "delivered_s": None, "watched_s": 0.0}
        return {"connected_after_s": round(self.up_at - self.dial_at, 1), "directions": sorted(self.ways), "up_share": round(self.up / max(self.looks, 1), 3),
                "delivered_s": None if self.done_at is None else round(self.done_at - self.up_at, 1), "watched_s": round(self.last - self.up_at, 1)}


def new_node(index: int, chain: Path, binary: Path | None = None) -> dict:
    """A node's key and data directory. Nothing is started, so another node can be told its key first."""
    node = {**GX.prepare_node(index, chain), "binary": str(binary) if binary else None, "height": int(chain.with_suffix(".height").read_text())}
    idf = json.loads("\n".join(ln for ln in (Path(node["dir"]) / "localnet" / "config" / "base_node_id.json").read_text().splitlines()
                               if not ln.lstrip().startswith("//")))
    node["node_id"] = idf.get("node_id") or node["pk"]
    return node


def launch(node: dict, console: str | None, extra: list[str] = (), look=lambda: None) -> GX.Console | None:
    """Starts it and waits for its tip; `look` is called while it waits."""
    args = [*AN.node_args(node, None), *extra]
    AN.run_node_container(node, [x for x in args if x != "--non-interactive-mode"] if console else args, tty=bool(console))

    def up() -> bool:
        look()
        return height(node["v4"]) >= node["height"]

    GX.wait_for(f"{node['name']} at height {node['height']}", up, CFG["tip_wait_s"])
    if not console:
        return None
    c = GX.Console(console, f"exec docker attach --sig-proxy=false {shlex.quote(node['name'])}")
    c.start()
    c.open_shell(CFG["status_wait_s"])
    return c


def pinned_args(node: dict) -> list[str]:
    """The operator of the started node names `node`: that makes it a chosen peer there."""
    return ["-p", f'base_node.pinned_peers=["{node["pk"]}::/ip4/{node["v4"]}/tcp/{AN.PORTS["p2p"]}"]']


def log_refusals(node: dict) -> None:
    """A node writes "retry later" from a busy peer at debug, which its log leaves out: this one node's log takes it in, so the cause of a wait can be read."""
    cfg = Path(node["dir"]) / "localnet" / "config" / "base_node" / "log4rs.yml"
    text, quiet = cfg.read_text(), "\n  agc:\n    level: info\n"
    if text.count(quiet) != 1:
        raise AN.Fail(f"{cfg} no longer has the sync's log level as this tool reads it")
    cfg.write_text(text.replace(quiet, quiet.replace("info", "debug")))


def teardown() -> None:
    for s in CONSOLES:
        subprocess.run(["tmux", "kill-session", "-t", f"={s}"], capture_output=True, check=False)
    M.teardown()


def one_run(name: str, v: dict | None, way: str | None, newcomer: bool, chains: Path, node: Path, numbers: dict, logs: Path, pinned: bool = True,
            beside: int | None = None) -> dict:
    """A fresh network: the donor, the target (`node` is its program) and the honest node, then the attack `v` (None: no attack), then all of it removed.
    A newcomer's container is started only when the attack is armed: a pinned one would be dialled, and served, before. `pinned` is read for a newcomer only.
    `beside` (a node index) is a second honest node, on the same heavier chain, that the TARGET dials (so it is a dialled peer, not a stranger), kept up for the
    whole run: the strangers-wait measure reads whether such a peer changes the inbound stranger's wait."""
    obs: dict = {"tool": None, "honest": None, "probes": [], **({"pinned": pinned} if newcomer else {})}
    tool = link = target = honest = aside_link = None      # what the cleanup looks at
    try:
        AN.ensure_network()
        donor = None
        if v and v["donor"]:
            donor = new_node(CFG["donor"], chains / "donor.tar")
            launch(donor, None)
        long = newcomer or bool(v and not v["donor"])
        if way:
            honest = new_node(CFG["honest"], chains / ("near.tar" if newcomer else "honest.tar"))
        target = new_node(CFG["target"], chains / ("long.tar" if long else "prefix.tar"), node)
        target_console = launch(target, CONSOLES[0], pinned_args(honest) if newcomer and pinned else [])
        if newcomer:
            log_refusals(honest)
        honest_console = launch(honest, CONSOLES[1]) if way and not newcomer else None
        if way:
            who, console = (honest, target_console) if way == "Outbound" else (target, honest_console)
            link = GX.DialLink(lambda first: console.cmds(GX.dial_commands(who["pk"], f"/ip4/{who['v4']}/tcp/{AN.PORTS['p2p']}", first)))
        if beside is not None:
            aside = new_node(beside, chains / "honest.tar")
            launch(aside, None)
            aside_link = GX.DialLink(lambda first: target_console.cmds(GX.dial_commands(aside["pk"], f"/ip4/{aside['v4']}/tcp/{AN.PORTS['p2p']}", first)))
        if newcomer:
            # It starts 20 blocks behind: a node checks all the headers it lacks before the first block, which is no part of the question
            delivered = lambda: height(honest["v4"]) > CFG["near_chain"]      # noqa: E731
        else:
            tip = AN.http_tip(honest["v4"])["hash"] if honest else None
            delivered = lambda: GX.at_hash(target, tip)()      # noqa: E731
        watch = Watch(target, honest, delivered, set(v["sources"]) if v else set())
        press_s, t0 = 0, time.monotonic()
        if v:
            press_s = press_seconds(v, numbers)
            tool = Tool(tool_command(v, target, donor, press_s), logs / f"{name}-tool.log")
            first = tool.first(CFG["arm_wait_s"])
            obs["armed_line"], t0 = first, time.monotonic()
            if first.get("phase") != "armed":
                obs["tool"] = first or {"armed": False, "why": "the tool said nothing"}
                return obs
        if v and not v["donor"]:
            obs["probes"].append({**probe_stream(target), "at_s": round(time.monotonic() - t0, 1)})
        if link:
            watch.dial_at = time.monotonic()
            if newcomer:
                launch(honest, None, look=watch.look)      # a pinned one may be connected before its tip is read
            link.start()
            if aside_link:
                aside_link.start()
        if v and "idle" in v["checks"]:
            watch.until(t0 + numbers["STREAM_IDLE_LIMIT"] + CFG["late_probe_after_s"] + 1)
            at = round(time.monotonic() - t0, 1)
            obs["probes"].append({**probe_stream(target), "at_s": at})
        if v:
            watch.until(t0 + press_s, stop=lambda: not tool.thread.is_alive())
            obs["tool"] = tool.last(CFG["end_wait_s"])
        else:
            watch.until(t0 + CFG["alone_wait_s"], stop=lambda: watch.done_at is not None)
        obs.update(hostile_seen=sorted(watch.seen), dialled_hostile=sorted(watch.dialled))
        if honest:
            obs["honest"] = {**watch.honest_reading(), "dial_errors": link.errors[:3],
                             "connected_at_s": None if watch.up_at is None else round(watch.up_at - t0, 1)}
        return obs
    except (AN.Fail, A.Fail, subprocess.SubprocessError, OSError, ValueError) as e:
        obs["error"] = f"{type(e).__name__}: {e}"[:600]
        return obs
    finally:
        try:
            if aside_link:
                aside_link.stop()
            if link:
                link.stop()
            if target:
                obs["target_stopped"] = AN.container_labels(target["name"]) is not None and not running(target["name"])
                text = M.log_since(target, {})
                (logs / f"{name}-target.log").write_text(text)
                if honest and obs["honest"]:
                    obs["honest"]["standing"] = {k: x for k, x in M.peer_standing(text, honest).items() if k in ("named_lines", "ban_lines", "box_lines")}
                    obs["honest"]["refusals"] = M.log_since(honest, {}).count("serving budget is spent")
            if tool:
                tool.close()
        except (AN.Fail, subprocess.SubprocessError, OSError) as e:
            obs["error"] = f"{obs.get('error', '')} while reading the end: {e}"[:600]
        finally:
            teardown()


# ---------------------------------------------------------------------------------------------------------------------------------------------
# the chains every run starts from
# ---------------------------------------------------------------------------------------------------------------------------------------------
def make_chains(out: Path) -> None:
    """Each chain is mined on one node, and saved once that node has ended: a copy of a running store may be torn."""
    shutil.rmtree(out, ignore_errors=True)
    out.mkdir(parents=True)
    for name, base, blocks in (("prefix", None, CFG["prefix"]), ("honest", "prefix", CFG["honest_blocks"]), ("donor", "prefix", CFG["donor_blocks"]),
                               ("near", "prefix", CFG["near_chain"] - CFG["prefix"]), ("long", "near", CFG["long_chain"] - CFG["near_chain"])):
        AN.say(f"chain {name}: {blocks} blocks")
        try:
            AN.ensure_network()
            if base:
                node = GX.prepare_node(CFG["donor"], out / f"{base}.tar")
            else:
                node = AN.node_addresses(CFG["donor"])
                nd = AN.RUN / f"node{CFG['donor']}"
                AN.run(["rm", "-rf", nd])
                grpc = AN.PORTS["host_grpc_base"] + CFG["donor"]
                node.update(dir=str(nd), pk=AN.init_node(nd), host_grpc=grpc, grpc=f"127.0.0.1:{grpc}")
            AN.run_node_container(node, AN.node_args(node, None))
            GX.wait_for(f"the node of the chain {name}", lambda: AN.http_tip(node["v4"]), CFG["tip_wait_s"])
            AN.mine(node, blocks)
            at, want = height(node["v4"]), blocks + (int((out / f"{base}.height").read_text()) if base else 0)
            if at != want:
                raise AN.Fail(f"the chain {name} is at height {at}, {want} wanted")
            AN.docker("stop", "-t", "60", node["name"], timeout=120)
            AN.run(["tar", "-C", GX.chain_dir(Path(node["dir"])), "-cf", out / f"{name}.tar", *GX.PARTS])
            (out / f"{name}.height").write_text(str(at))
        finally:
            teardown()


# ---------------------------------------------------------------------------------------------------------------------------------------------
# the machine
# ---------------------------------------------------------------------------------------------------------------------------------------------
def probe_machine(work: Path) -> dict:
    """It only reads."""
    procs, mine = TH.read_processes()
    meminfo = dict(re.findall(r"^(MemTotal|MemAvailable):\s+(\d+) kB", Path("/proc/meminfo").read_text(), re.M))
    disk = next(p for p in (work, *work.parents) if p.exists())
    return {"cores": os.cpu_count() or 1, "load1": os.getloadavg()[0], "mem_total_gb": int(meminfo["MemTotal"]) * 1024 / 1e9,
            "mem_available_mb": int(meminfo["MemAvailable"]) // 1024, "disk_free_gb": shutil.disk_usage(disk).free / 1e9,
            "busy": TH.busy_processes(procs, mine, ("testnet_rehearsal.py",)), "sessions": TH.tmux_sessions(),
            "missing": [p for p in ("docker", "tmux", "tar", "ss", "git") if not shutil.which(p)]}


def not_ready(s: dict, build: bool) -> list[str]:
    """PURE. Why nothing may be started here (empty: it may)."""
    bad = TH.busy_problems("this machine", s, CFG["need_free_mb"], TH.CFG["start_load_share"]) + [f"`{p}` is not installed" for p in s["missing"]]
    disk = CFG["disk_build_gb" if build else "disk_gb"]
    for have, need, what in ((s["cores"], CFG["min_cores"], "processor threads"), (s["mem_total_gb"], CFG["min_total_gb"], "GB of memory"),
                             (s["disk_free_gb"], disk, "GB of disk free")):
        if have < need:
            bad.append(f"this machine has {have:.1f} {what}, {need} are needed")
    return bad


def docker_not_ready() -> list[str]:
    if AN.docker("info", check=False).returncode != 0:
        return ["docker does not answer this user"]
    bad = AN.check_no_leftovers(*AN.all_prefixed())
    if AN.docker("image", "inspect", AN.IMAGE, check=False).returncode != 0:
        bad.append(f"the image {AN.IMAGE} is missing: docker build -t {AN.IMAGE} - < testnet/Dockerfile.l0")
    return bad


LISTEN = ("import socket\ns=socket.create_server(('0.0.0.0',%d))\nwhile True:\n c,a=s.accept()\n c.sendall(a[0].encode())\n c.close()\n" % AN.PORTS["p2p"])
CONNECT = ("import socket,sys\nfor ip in sys.argv[2:]:\n c=socket.create_connection((sys.argv[1],%d),5,(ip,0))\n print(c.recv(64).decode())\n" % AN.PORTS["p2p"])


def network_questions(ask: dict) -> list[str]:
    """PURE. What of this machine's docker keeps every leg from running (empty: nothing)."""
    bad = []
    if ask["node_starts"] is not True:
        bad.append("the node's program does not start in the image (is this machine's C library newer than the image's?)")
    if ask["between_containers"] != ask["asked_from"]:
        bad.append(f"a container does not reach another from each of its addresses: asked from {ask['asked_from']}, seen as {ask['between_containers']}")
    if ask["host_to_container"] is not True:
        bad.append("this machine does not reach a container by its address, so no tip can be read")
    return bad


def ask_docker(plain: Path) -> dict:
    """The three things every leg needs, asked with two small containers before any node starts, and one that none needs (recorded): may a process in a
    container signal another there? Nothing here stops a program that way; containers are stopped from outside."""
    a, b, second = ({**AN.hostile_addresses(1)[0], "name": f"{AN.PREFIX}{n}", "v4": ip, "v6": f"fd20:7a00::9{i}"}
                    for i, (n, ip) in enumerate((("ask0", "10.247.3.10"), ("ask1", "10.243.3.10"), ("", "10.246.3.10"))))
    asked = [b["v4"], second["v4"]]
    out = {"asked_from": asked, "between_containers": [], "host_to_container": False}
    try:
        AN.ensure_network()
        AN.docker(*AN.hostile_docker_args(a, a["name"], detach=True), "python3", "-c", LISTEN)
        time.sleep(2)
        r = AN.docker(*S2.docker_args(b, b["name"]), *S2.with_ips([second["v4"]], ["python3", "-c", CONNECT, a["v4"], *asked]), check=False, timeout=60)
        out["between_containers"] = r.stdout.split()
        try:
            with socket.create_connection((a["v4"], AN.PORTS["p2p"]), 5):
                out["host_to_container"] = True
        except OSError:
            pass
        one_off = ["run", "--rm", "--label", f"{AN.LABEL_K}={AN.LABEL_V}", "--network", "none", "--name", b["name"]]
        out["node_starts"] = AN.docker(*one_off, "-v", f"{plain / 'agc_node'}:/n:ro", AN.IMAGE, "/n", "--version", check=False, timeout=60).returncode == 0
        out["signals_inside_a_container"] = AN.docker(*one_off, AN.IMAGE, "sh", "-c", "sleep 9 & kill $!", check=False, timeout=60).returncode == 0
        return out
    finally:
        teardown()


# ---------------------------------------------------------------------------------------------------------------------------------------------
# the whole run
# ---------------------------------------------------------------------------------------------------------------------------------------------
def picked(names: list[str]) -> list[dict]:
    """PURE. The cases of `names`, each a leg or one `leg/case`."""
    return [v for v in VARIANTS if v["leg"] in names or f"{v['leg']}/{v['variant']}" in names]


def runs_of(v: dict) -> int:
    return 1 + len(v["reds"]) + ("contrast" in v)


def estimate(legs: list[str], build: bool) -> list[tuple[str, int]]:
    """PURE. Minutes, rounded up from the first runs: each attack once, once more for each red control and each second reading."""
    rows = [(name, sum(v["minutes"] * runs_of(v) for v in picked([name]))) for name in legs if name not in MEASURE_LEGS]
    rows += [(name, measure(name)["minutes"]) for name in legs if name in MEASURE_LEGS]
    return [*([("build", MINUTES["build"])] if build else []), ("chains and machine", MINUTES["other"]), ("no attack", MINUTES["control"] * len(CONTROLS)), *rows]


def plan_text(legs: list[str], build: bool) -> str:
    rows = estimate(legs, build)
    lines = [f"{name:20s} about {m:3d} min" for name, m in rows] + [f"{'in all':20s} about {sum(m for _, m in rows) / 60:.1f} h (estimates)"]
    for v in picked(legs):
        lines.append(f"{v['leg']}/{v['variant']}: {len(v['sources'])} identities at {len(set(v['sources']))} addresses in "
                     f"{len({network_of(x) for x in v['sources']})} network(s); red controls: {', '.join(v['reds'])}"
                     + (f"; second reading: {v['contrast']}" if "contrast" in v else ""))
    for name in (leg for leg in legs if leg in MEASURE_LEGS):
        m = measure(name)
        lines.append(f"{name}: MEASURES, no verdict; K in {m['ks']}" + (f" (+ one at K={m['beside_k']} with a dialled peer beside)" if "beside_k" in m else ""))
    return "\n".join(lines)


def leg_verdicts(legs: list[str], done: dict) -> dict:
    """PURE. `done`: `leg/variant` -> verdict. A variant that has none was not run."""
    out = {}
    cases = picked(legs)
    for leg in dict.fromkeys(v["leg"] for v in cases):
        parts = {v["variant"]: done.get(f"{leg}/{v['variant']}", {"verdict": NOT_RUN, "reasons": ["the run ended before it"]}) for v in cases if v["leg"] == leg}
        out[leg] = {"verdict": worst([p["verdict"] for p in parts.values()]), "variants": parts}
    return out


def publishable(text: str, home: str, user: str, repo: str) -> str:
    """PURE. No home path and no user name: a record is published."""
    for real, short in ((repo, "."), (home, "~")):
        text = text.replace(real, short)
    return re.sub(rf"(?<![A-Za-z0-9_]){re.escape(user)}(?![A-Za-z0-9_])", "<user>", text) if user else text


def write(path: Path, record: dict) -> None:
    path.parent.mkdir(parents=True, exist_ok=True)
    path.write_text(publishable(json.dumps(record, indent=1, default=str), str(Path.home()), getpass.getuser(), str(REPO)) + "\n")


def run_legs(legs: list[str], builds: Path, work: Path, record: dict, save, runner=one_run) -> None:
    """The honest peer alone, then each variant on the node as it is, then its second reading and its red controls, if there is a pass to test."""
    numbers, logs = node_numbers(), work / "logs"
    shutil.rmtree(logs, ignore_errors=True)
    logs.mkdir(parents=True)
    record["node_numbers"], chains = numbers, work / "chains"
    wanted = picked(legs)
    need = {"newcomer" if not v["donor"] else "block-dialled" if v["honest"] == "Outbound" else "block-stranger" for v in wanted if v["honest"]}
    alone = {}
    for name in (c for c in CONTROLS if c in need):
        AN.say(f"no attack: {name}")
        obs = runner(name, None, CONTROLS[name], name == "newcomer", chains, builds / "plain" / "agc_node", numbers, logs)
        why = link_problem(obs, {"honest": CONTROLS[name]}, "newcomer_setup_max_s" if name == "newcomer" else "setup_max_s")
        alone[name] = None if why else obs["honest"]["delivered_s"]
        record["no_attack"][name] = {"delivered_s": alone[name], "why": why or obs.get("error"), "reading": obs}
        save()
    for v in wanted:
        key, press_s = f"{v['leg']}/{v['variant']}", press_seconds(v, numbers)
        newcomer, t0 = bool(v["honest"]) and not v["donor"], time.monotonic()

        def attack(program: str, checks: list[str], pinned: bool = True) -> tuple[dict, dict]:
            AN.say(f"{key} on the node {program}{'' if pinned else ', the newcomer not pinned'}")
            obs = runner(f"{v['leg']}-{v['variant']}-{program}{'' if pinned else '-not-pinned'}", v, v["honest"], newcomer, chains, builds / program / "agc_node", numbers,
                         logs, pinned)
            return obs, judge_run(obs, v, checks, press_s, numbers, alone)

        obs, main = attack("plain", v["checks"])
        row = record["runs"][key] = {"press_s": press_s, "plain": {"checks": main, "reading": obs}, "reds": {}}
        harm = honest_harm(obs)
        save()
        reds: dict = {}
        second = None
        if not harm and all(r["reading"] == HELD for r in main.values()):
            if "contrast" in v:
                second_obs, second = attack("plain", [v["contrast"]], pinned=False)
                row["second"] = {"checks": second, "reading": second_obs}
                harm += honest_harm(second_obs)
                save()
            for patch, checks in v["reds"].items():
                red_obs, reds[patch] = attack(patch, checks)
                row["reds"][patch] = {"removed": B.REDS[patch], "checks": reds[patch], "reading": red_obs}
                save()
        record["done"][key] = verdict = judge_variant(v, main, harm, reds, second)
        row["minutes"] = round((time.monotonic() - t0) / 60, 1)
        AN.say(f"{key}: {verdict['verdict']}: {'; '.join(verdict['reasons'])[:400]}")
        save()


# ---------------------------------------------------------------------------------------------------------------------------------------------
# the two measuring legs (runners; the numbers are read from these, no verdict)
# ---------------------------------------------------------------------------------------------------------------------------------------------
def wait_variant(k: int, m: dict) -> dict:
    """The synthetic attack of one strangers-wait reading: a tip flood from K networks, pressed to the measure's cap."""
    nets = measure_networks(k)
    return {"leg": "strangers-wait", "variant": f"k{k}", "tool": m["tool"], "headers": m["headers"], "donor": True,
            "sources": sources(*((n, m["per_network"], m["per_network"]) for n in nets)), "honest": "Inbound", "checks": [], "press": "wait_cap_s"}


def merged_span(intervals: list, lo: float, hi: float) -> float:
    """PURE. Seconds of [lo, hi] covered by the union of the intervals."""
    total, cur = 0.0, lo
    for a, b in sorted((max(lo, a), min(hi, b)) for a, b in intervals if b > lo and a < hi):
        cur = max(cur, a)
        if b > cur:
            total += b - cur
            cur = b
    return total


def flood_holds(tool: dict, n: dict) -> list:
    """PURE. How long each turn of a tip flood held the gate. The tool reports when a turn began and no end: an identity of a flood says nothing more, so the
    node ends its turn after `ZERO_WORK_LIMIT`, or earlier, when the next turn begins."""
    at = [t["at_s"] for t in (tool.get("turns") or []) if "at_s" in t]
    ends = [*at[1:], float("inf")]
    return [{"from_s": a, "held_s": round(min(n["ZERO_WORK_LIMIT"], b - a), 3)} for a, b in zip(at, ends)]


def wait_attack(tool: dict, lo: float, hi: float, n: dict) -> dict:
    """PURE. How the gate was held while the stranger waited ([lo, hi] in the tool's own clock): networks that had a turn, the share of the wait in which an
    attacker held the gate, the turn lengths, and whether the longest turn was as long as the node allows (the tool ending a turn early is not the worst case)."""
    turns = [t for t in (tool.get("turns") or []) if lo - n["POLL_INTERVAL"] <= t.get("at_s", -1) <= hi]
    holds = flood_holds(tool, n)
    spans = [(h["from_s"], h["from_s"] + h["held_s"]) for h in holds if "from_s" in h and "held_s" in h]
    lens = sorted(h["held_s"] for h in holds if "held_s" in h and h["from_s"] < hi and h["from_s"] + h["held_s"] > lo)
    span = hi - lo
    return {"networks_with_a_turn": len({network_of(t["ip"]) for t in turns}), "turns": len(turns),
            "gate_held_share": round(merged_span(spans, lo, hi) / span, 3) if span > 0 else 0.0,
            "turn_len_s": ({"min": lens[0], "median": round(lens[len(lens) // 2], 1), "max": lens[-1]} if lens else None),
            "as_long_as_allowed": bool(lens and max(lens) >= n["ZERO_WORK_LIMIT"] - n["POLL_INTERVAL"])}


def wait_reading(obs: dict, k: int, n: dict, min_held_share: float = 0.8) -> dict:
    """PURE. One connection of the honest stranger turned into a reading. It is `invalid` (out of the statistics, counted beside them) when the run errored, the
    stranger never connected, it was not an inbound stranger, or — for K > 0 — the attack did not hold (fewer than K networks had a turn, or the gate stood free
    for more than `1 - min_held_share` of the wait). A stranger served quickly only BECAUSE the attack could not hold the gate is thus told from a real serve."""
    honest, why = obs.get("honest") or {}, []
    delivered, lo, watched, dirs = honest.get("delivered_s"), honest.get("connected_at_s"), honest.get("watched_s"), honest.get("directions") or []
    if obs.get("error"):
        why.append(f"the run errored: {obs['error']}")
    if lo is None or not dirs:
        why.append("the honest peer never connected")
    elif "Inbound" not in dirs:
        why.append(f"the honest peer was not an inbound stranger (directions {dirs})")
    attack = None
    if k and lo is not None:
        span = delivered if delivered is not None else watched
        # The stranger's times count from the moment the attack was armed, the tool's from its own start.
        tool = obs.get("tool") or {}
        at = lo + (tool.get("armed_at_s") or 0.0)
        attack = wait_attack(tool, at, at + (span or 0), n) if span else None
        if attack is None:
            why.append("the wait window could not be read")
        else:
            if attack["networks_with_a_turn"] < k:
                why.append(f"only {attack['networks_with_a_turn']} of {k} networks had a turn: the attack did not hold the gate")
            if attack["gate_held_share"] < min_held_share:
                why.append(f"the gate stood free for {round((1 - attack['gate_held_share']) * 100)}% of the wait: the attack did not hold it")
    return {"delivered_s": delivered, "served": delivered is not None, "valid": not why, "why_invalid": why,
            "connected_after_s": honest.get("connected_after_s"), "directions": dirs, "attack": attack, "reading": obs}


def wait_block(conns: list, k: int, cap: float, extra: dict | None = None) -> dict:
    """PURE. The statistics of one K: over the VALID readings only, with the invalid ones counted beside them."""
    valid = [c["delivered_s"] for c in conns if c["valid"]]
    early = [c["attack"]["as_long_as_allowed"] for c in conns if c["valid"] and c.get("attack")]
    return {"networks": 0 if k == 0 else len(measure_networks(k)), "cap_s": cap, "connections": conns,
            "invalid": sum(not c["valid"] for c in conns), "turns_as_long_as_allowed": (all(early) if early else None),
            "stats": wait_stats(valid, cap), **(extra or {})}


def strangers_wait_run(m: dict, chains: Path, node: Path, numbers: dict, logs: Path, save, out: dict) -> None:
    """For each K (0 = no attack), connect the inbound honest stranger `connections` times and record the time for the target's tip to reach the stranger's
    block, while proving that the attack held the gate. Then once more at `beside_k` with a second honest peer the target DIALLED beside it. An error, a peer
    that never connected, one connected only by the target's dial, or — for K > 0 — an attack that did not hold, is `invalid`: out of the statistics."""
    cap = m["cap_s"]
    plan = [(k, f"k{k}", None) for k in m["ks"]] + [(m["beside_k"], f"k{m['beside_k']}-beside", CFG["beside"])]
    for k, key, beside in plan:
        v = None if k == 0 else wait_variant(k, m)
        conns = []
        for i in range(m["connections"]):
            AN.say(f"strangers-wait: {key}, connection {i + 1} of {m['connections']}")
            obs = one_run(f"strangers-wait-{key}-{i}", v, "Inbound", False, chains, node, numbers, logs, beside=beside)
            conns.append(wait_reading(obs, k, numbers))
            out[key] = wait_block(conns, k, cap, {"dialled_peer_index": beside} if beside is not None else None)
            save()


def agc_pay(plain: Path, *args: str) -> dict:
    """One JSON line from the wallet tool `agc_pay`, built into `plain/`."""
    r = subprocess.run([str(plain / "agc_pay"), *args], capture_output=True, text=True, timeout=300)
    if r.returncode != 0:
        raise AN.Fail(f"agc_pay {args[0]} failed: {r.stderr.strip()[-400:]}")
    rows = [ln for ln in r.stdout.splitlines() if ln.startswith("{")]
    if not rows:
        raise AN.Fail(f"agc_pay {args[0]} printed no JSON: {r.stdout.strip()[-200:]}")
    return json.loads(rows[-1])


def award_wire(plain: Path, work: Path, city: int, expiry_epoch: int, code: int) -> str:
    """A valid award for `city`, signed with its LocalNet key: the hex of the item's wire. Offline (no node): the node decides admission."""
    out = work / f"award-{city}-{code:08x}.json"
    built = agc_pay(plain, "award", "--city", str(city), "--total", str(COIN), "--expiry-epoch", str(expiry_epoch),
                    "--code", f"{code:064x}", "--out", str(out), "--no-preflight")
    wire = built.get("wire")
    if not wire:
        raise AN.Fail(f"agc_pay award for city {city} printed no wire: {built}")
    return wire


def slh_region_of(wire_hex: str) -> tuple[int, int]:
    """PURE. `(start, len)` of the SLH-DSA half of an item whose hybrid signature ends the wire: the 64-byte Ed25519 half first, then the SLH-DSA half."""
    at = len(bytes.fromhex(wire_hex)) - SIG
    if at < 0:
        raise AN.Fail(f"an item of {len(wire_hex) // 2} B is shorter than one hybrid signature ({SIG} B)")
    return at + ED, SIG - ED


def build_item_wires(plain: Path, work: Path, m: dict, target: dict) -> tuple[list[str], str, tuple[int, int]]:
    """The valid items the honest senders offer (a disjoint set each, the one with credit including its warm-up tries) and the genuine base the attackers
    break, plus the SLH-DSA window they flip. Built against the target's tip epoch, so each award's expiry is in range."""
    height = (AN.http_tip(target["v4"]) or {}).get("height") or CFG["prefix"]
    epoch = height // CFG["epoch_blocks"]
    expiry = epoch + 5      # at most 6 epochs after the registration epoch (the current one)
    offers = max(1, -(-m["press_s"] // (m["honest_every_ms"] // 1000)))      # ceil: offers one honest sender could make in the flood
    per_sender = offers + CREDIT_WARMUP + 2      # the credit sender spends some on the warm-up; a margin keeps none a copy
    valid = [award_wire(plain, work, m["city"], expiry, c) for c in range(2 * per_sender)]      # two honest senders, a disjoint set each
    base = award_wire(plain, work, m["broken_city"], expiry, 0xB00)      # genuine; the tool flips one SLH-DSA byte of it per offer
    return valid, base, slh_region_of(base)


def items_command(target: dict, sources_ips: list[str], honest_ip: str, credit_ip: str, base: str, region: tuple[int, int], valid: list[str], press_s: int,
                  every_ms: int) -> list[str]:
    """The docker command that runs `addr-items` from one container holding every sender's address."""
    h = AN.hostile_addresses(1)[0]
    sub = ["addr-items", *(x for ip in sources_ips for x in ("--source", ip)), "--press-secs", str(press_s),
           "--broken-wire", base, "--slh-region", f"{region[0]}:{region[1]}", *(x for w in valid for x in ("--valid-wire", w)),
           "--honest", honest_ip, "--credit", credit_ip, "--honest-every-ms", str(every_ms)]
    args = S2.docker_args(h, TOOL)
    for flag, value in (("--memory", f"{CFG['tool_mb']}m"), ("--pids-limit", str(CFG['tool_pids']))):
        args[args.index(flag) + 1] = value
    held = sorted({*sources_ips, honest_ip, credit_ip})
    return ["docker", *args, *S2.with_ips(held, AN.tool_argv(target, h, sub))]


def cpu_seconds(name: str) -> float | None:
    """The container's CPU so far, in seconds, from its cgroup (v2). `None` if it cannot be read."""
    r = AN.docker("exec", name, "cat", "/sys/fs/cgroup/cpu.stat", check=False)
    match = re.search(r"usage_usec (\d+)", r.stdout)
    return int(match[1]) / 1e6 if match else None


def mine_through(target: dict, stop: threading.Event, every_s: float, blocks: list) -> None:
    """Mine one block at a time on the target, about every `every_s`, until `stop`: the node's time per block while the flood runs. Each block's wall-clock
    gap from the last is recorded; a block that cannot be mined (no miner reachable) stops the thread and is noted once."""
    last = time.monotonic()
    while not stop.wait(every_s):
        at = time.monotonic()
        try:
            rows = AN.mine(target, 1)
        except (AN.Fail, subprocess.SubprocessError, OSError) as e:
            blocks.append({"error": f"{type(e).__name__}: {e}"[:200]})
            return
        blocks.append({"at_s": round(at - last, 2), "interval_s": round(time.monotonic() - at, 2),
                       "height": (rows[-1].get("height") if rows else None)})
        last = time.monotonic()


def item_flood_run(m: dict, plain: Path, chains: Path, numbers: dict, logs: Path, save, out: dict) -> None:
    """For each K (0 = no attack), run the item flood and record what the node answered, how long the node took per block while it ran, and the CPU it spent.
    The honest stranger (net 242) and the honest sender with credit (net 247) are addresses the one hostile container holds, not nodes; only the target is a
    node. The attackers' networks (K of them) never overlap those two."""
    honest_ip, credit_ip = "10.242.9.10", "10.247.9.10"      # a free net each; not the target's (244) or an attacker's
    for k in m["ks"]:
        name = f"item-flood-k{k}"
        AN.say(f"item-flood: K={k}")
        tool = target = None
        blocks: list = []
        mining = threading.Event()
        miner: threading.Thread | None = None
        obs: dict = {"k": k, "networks": len(measure_networks(k))}
        try:
            AN.ensure_network()
            target = new_node(CFG["target"], chains / "prefix.tar", plain / "agc_node")
            launch(target, None)
            work = logs / f"{name}-wires"
            work.mkdir(parents=True, exist_ok=True)
            valid, base, region = build_item_wires(plain, work, m, target)
            srcs = sources(*((n, m["per_network"], m["per_network"]) for n in measure_networks(k))) if k else []
            argv = items_command(target, srcs, honest_ip, credit_ip, base, region, valid, m["press_s"], m["honest_every_ms"])
            tool = Tool(argv, logs / f"{name}-tool.log")
            first = tool.first(CFG["arm_wait_s"])
            obs["armed_line"] = first
            if first.get("phase") != "armed":
                obs["tool"] = first or {"armed": False, "why": "the tool said nothing"}
            else:
                cpu_before = cpu_seconds(target["name"])
                miner = threading.Thread(target=mine_through, args=(target, mining, m["honest_every_ms"] / 1000, blocks), daemon=True)
                miner.start()
                time.sleep(m["press_s"] + 5)
                mining.set()
                miner.join(timeout=120)
                obs["tool"] = tool.last(CFG["end_wait_s"])
                cpu_after = cpu_seconds(target["name"])
                obs["cpu_seconds"] = None if cpu_before is None or cpu_after is None else round(cpu_after - cpu_before, 1)
            obs["blocks"] = blocks
            obs["block_intervals_s"] = [b["interval_s"] for b in blocks if "interval_s" in b]
            obs["summary"] = flood_summary(obs["tool"] or {})
            obs["credit_proofs"] = (obs["tool"] or {}).get("credit_proofs") or (first or {}).get("credit_proofs")
            obs["target_stopped"] = AN.container_labels(target["name"]) is not None and not running(target["name"])
        except (AN.Fail, A.Fail, subprocess.SubprocessError, OSError, ValueError) as e:
            obs["error"] = f"{type(e).__name__}: {e}"[:600]
        finally:
            mining.set()
            if miner:
                miner.join(timeout=120)
            if target:
                try:
                    (logs / f"{name}-target.log").write_text(M.log_since(target, {}))
                except (AN.Fail, OSError):
                    pass
            if tool:
                tool.close()
            teardown()
        obs["attack_held"] = flood_held_for(obs, k)
        out[f"k{k}"] = obs
        save()


def run_measures(legs: list[str], builds: Path, work: Path, record: dict, save) -> None:
    """The measuring legs asked for. Each writes its raw readings under `record["measures"][leg]` and the word `measured` (or `invalid`)."""
    numbers, logs, chains, plain = node_numbers(), work / "logs", work / "chains", builds / "plain"
    for leg in (name for name in legs if name in MEASURE_LEGS):
        m = measure(leg)
        AN.say(f"measure: {leg}")
        out: dict = {}
        record.setdefault("measures", {})[leg] = block = {"kind": m["kind"], "readings": out}
        if m["kind"] == "wait":
            strangers_wait_run(m, chains, plain / "agc_node", numbers, logs, save, out)
            # the leg stands if at least one reading of an attacked K held the gate and was valid; if every attacked reading was invalid, the attack never held
            attacked = [r for key, blk in out.items() if key != "k0" for r in blk["connections"]]
            held = [r for r in attacked if r["valid"] and r.get("attack")]
            block["verdict"] = "measured" if held else INVALID
            if not held:
                block["why_invalid"] = ["no attacked reading held the gate: the attack did not hold in any connection"]
        else:
            block["stage_actions"] = STAGE_ACTION_NOTE
            item_flood_run(m, plain, chains, numbers, logs, save, out)
            held = [why for r in out.values() for why in (r.get("attack_held") or [])]
            block["verdict"] = measure_word(held)
            if held:
                block["why_invalid"] = held
        save()


def main(argv: list | None = None) -> int:
    ap = argparse.ArgumentParser(description=__doc__, formatter_class=argparse.RawDescriptionHelpFormatter)
    ap.add_argument("--leg", action="append", choices=[*LEGS, *CASES, *MEASURE_LEGS], metavar="LEG[/CASE]")
    ap.add_argument("--plan", action="store_true")
    ap.add_argument("--check-machine", action="store_true")
    ap.add_argument("--no-build", action="store_true")
    ap.add_argument("--work", type=Path, default=WORK, help="builds, chains and logs (about 15 GB while building)")
    ap.add_argument("--record", type=Path, help="where the JSON record goes (default testnet/results/serving-attacks/)")
    a = ap.parse_args(argv)
    legs, build = a.leg or [*LEGS, *MEASURE_LEGS], not (a.no_build or a.check_machine)
    if a.plan:
        print(plan_text(legs, build))
        return 0
    path = a.record or REPO / "testnet" / "results" / "serving-attacks" / f"{time.strftime('%Y%m%dT%H%M%S')}.json"
    builds, work, patches = a.work / "builds", a.work, [p for p in B.REDS if any(p in v["reds"] for v in picked(legs))]
    machine = probe_machine(work)
    record = {"verdict": NOT_RUN, "started": time.strftime("%F %T %z"), "machine": {k: x for k, x in machine.items() if k not in ("busy", "sessions")},
              "scope": "LocalNet, one machine, docker addresses. [CANDIDATE].", "estimate_minutes": dict(estimate(legs, build)), "no_attack": {}, "runs": {}, "done": {}}
    why = not_ready(machine, build)
    try:
        why = why or docker_not_ready()
        AN.safe_run_dir()
        AN.safe_run_dir(work)
        if not why and not build:
            why = B.problems(builds, patches)
        if not why and build and B.dirty():
            why = ["the tree has changes that are not committed: the builds are of the commit"]
    except (AN.Fail, B.Fail) as e:
        why = [*why, str(e)]
    if why:
        print(f"serving_attacks: not run, nothing was started: {'; '.join(why)}", file=sys.stderr)
        write(path, {**record, "why": why, "legs": leg_verdicts(legs, {})})
        return 2

    def interrupt(_signum, _frame):
        raise KeyboardInterrupt

    for sig in (signal.SIGTERM, signal.SIGHUP):
        if signal.getsignal(sig) != signal.SIG_IGN:      # under nohup SIGHUP stays ignored
            signal.signal(sig, interrupt)

    def save() -> None:
        write(path, {**record, "legs": leg_verdicts(legs, record["done"])})

    AN.BIN = AN.EX = builds / "plain"
    AN.RUN.mkdir(parents=True, exist_ok=True)
    code = 1
    try:
        if build:
            B.build_all(builds, AN.say, patches)      # only what these cases need
        record["builds"] = json.loads((builds / "builds.json").read_text())
        record["docker"] = ask_docker(builds / "plain")
        stop = network_questions(record["docker"])
        if stop:
            record["why"] = stop
            record["done"] = {f"{v['leg']}/{v['variant']}": {"verdict": NOT_RUN, "reasons": stop} for v in VARIANTS}
        elif a.check_machine:
            record["why"], code = ["only the machine was asked"], 0
        else:
            make_chains(work / "chains")
            run_legs(legs, builds, work, record, save)
            run_measures(legs, builds, work, record, save)
    except KeyboardInterrupt:
        record["why"] = ["the run was stopped by a signal"]
    except Exception as e:      # noqa: BLE001. Whatever it was, the record says so and the cleanup below runs
        record["why"] = [f"{type(e).__name__}: {e}"[:800]]
    finally:
        for sig in (signal.SIGINT, signal.SIGTERM, signal.SIGHUP):
            signal.signal(sig, signal.SIG_IGN)      # a second signal must not cut the cleanup short
        try:
            teardown()
            shutil.rmtree(work / "chains", ignore_errors=True)
            for d in AN.RUN.glob("node*"):
                shutil.rmtree(d, ignore_errors=True)
            record["left"] = AN.check_no_leftovers(*AN.all_prefixed()) + [f"tmux session {s}" for s in TH.tmux_sessions() if s in CONSOLES]
        except (AN.Fail, OSError) as e:
            record["left"] = [f"the cleanup failed: {e}"]
        record["finished"] = time.strftime("%F %T %z")
        result = leg_verdicts(legs, record["done"])
        record["verdict"] = worst([x["verdict"] for x in result.values()])
        save()
    for leg, x in result.items():
        print(f"  {x['verdict']:8s} {leg}: " + "; ".join(f"{k} {p['verdict']} ({p['reasons'][0][:160]})" for k, p in x["variants"].items()))
    measures = record.get("measures", {})
    for leg, block in measures.items():
        print(f"  {block['verdict']:8s} {leg} (measured)")
    print(f"serving_attacks: {record['verdict']}{'; ' + '; '.join(record['why']) if record.get('why') else ''}{'; LEFT BEHIND: ' + '; '.join(record['left']) if record['left'] else ''}\nrecord: {path}")
    if record["left"]:
        return 1
    if any(block["verdict"] == INVALID for block in measures.values()):
        return 1
    # a measuring leg that ran is a success of its own (the numbers stand); only the attack legs carry a pass/fail
    if not result and measures:
        return 0
    return 0 if record["verdict"] == PASS else code


if __name__ == "__main__":
    sys.exit(main())
