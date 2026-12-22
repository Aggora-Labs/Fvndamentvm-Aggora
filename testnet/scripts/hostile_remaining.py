#!/usr/bin/env python3
"""Story 20.9 (D-834): the shared pieces of the hostile peer's remaining attack-list scripts, and the record of what this story's time box
did NOT build.

Each script of this story is its own file (`push_squat.py`, `listener_saturation.py`): a script's network, its refusal and its restart
variant are stated in ITS OWN header and checked at its OWN start (`push_squat.py` needs no address mode — the push-slot defence is keyed
by CHOSEN vs STRANGER, not by address range, so its red control is dial direction, not loopback; `listener_saturation.py` needs 20.7's
address mode and refuses a loopback target outright, since the per-address cap is exempt there). This module holds only what is
genuinely common: the pure NOT-BUILT record below, and `restart_record`, the one shape every "then the victim restarts" variant reports in.

python3 -m unittest testnet/scripts/test_story_20_9.py
"""
from __future__ import annotations

from typing import Any

# ---------------------------------------------------------------------------------------------------------------
# Story 20.9's time box (the spec's own escape valve): what this session did NOT build, and why. Filed in the
# ledger (DW-1478's range, server block DW-1300..DW-1499) alongside this story's results; NOT a silent gap.
# ---------------------------------------------------------------------------------------------------------------
NOT_BUILT: dict[str, dict[str, str]] = {
    "stream-drip": {
        "ac": "a stream read at one item per 59 s from four address ranges",
        "reason": ("PARTLY BUILT (stream_drip.py, Cmd::StreamDrip/StreamProbe), now with a node-side reading (an own-address probe while the drip is held): the control is sound in form, but the ATTACK reads INVALID live, because the own-address probe is served, so the 59 s drip does not hold the node's per-address table in this setup (a chain of 6 and of 600 headers). Originally: needs a new hostile-peer Cmd that reads `sync_agc_headers` at a controlled pace from several identities on 20.7's "
                   "address-mode network, each in its own /16 (to test MAX_STREAMS_PER_ADDRESS); `push-squat`'s own Rust and live build "
                   "already spent this session's time box, and this script could not be written, compiled and run with confidence in the "
                   "time left"),
        "next_step": "a `Cmd::SlowDrip` beside `PushSquat` in agc_hostile_peer.rs (same file, no new .rs): read one item every 59 s "
                     "(just under STREAM_IDLE_LIMIT) from `--ids` identities, driven by addr_net.py's hostile_addresses across 4 /16s",
        "dw": "DW-1484",
    },
    "budget-drain": {
        "ac": "a drain of the strangers' build bucket and of the serving budget",
        "reason": ("the per-peer buckets (HeaderWindows, FetchWindows, push_slots.rs) and the node-wide ServingBudget (SERVING_WINDOW_BYTES) "
                   "have NO reservation for a chosen peer (read in this session: `ServingBudget`'s own doc only promises the budget cannot "
                   "be MULTIPLIED by identities, not that a chosen peer is served ahead of a drained one) — a live script would either show "
                   "a known, accepted gap as a 'finding' with no real news, or need the node's own disk-read counters wired into the report "
                   "to say which bucket actually bit; neither was buildable with confidence in the time left"),
        "next_step": "first a ruling (room, not this story): should a chosen peer's serving reads be reserved from ServingBudget the way "
                     "push slots are from Story 20.12a? If yes, that is a node-policy story before this script is worth writing",
        "dw": "DW-1485",
    },
    "peer-row-planting": {
        "ac": "planting peer rows by claims and by sync replies",
        "reason": ("E11's rows are planted by DHT Join and Discovery messages (dht/network_discovery/on_connect.rs, "
                   "dht/peer_validator.rs); this tool speaks ONLY the sync RPC protocol (t/agcsync/1) over `tari_comms`, never the DHT "
                   "messaging protocol, so a hostile identity here cannot send a Join or a Discovery at all — wiring that in means adding "
                   "`tari_p2p`'s Dht builder to `spawn_comms`, a materially bigger change to the one file this story may touch than this "
                   "session's time box allows to get right and compiled"),
        "next_step": "add `tari_p2p::DhtBuilder` to `spawn_comms` behind a flag (still `agc_hostile_peer.rs`, no new .rs file), then a "
                     "`Cmd::PlantRows` that sends a Join and a Discovery claiming addresses and checks the target's own peer table "
                     "(console `list-peers`) for rows it never dialled",
        "dw": "DW-1486",
    },
    "identity-churn": {
        "ac": "identity churn over hours against sessions, streams, the gate and bans, each again after a restart",
        "reason": ("buildable in principle by looping `session-fill`, `stream-pin` and `push-squat` with fresh identities at a stated, "
                   "compressed rate (the spec's own allowance), but a compressed multi-leg run across sessions, streams, the gate AND bans, "
                   "each with its own restart variant, is a long live-network orchestration this session could not also fit after building "
                   "and compiling `push-squat` and `listener-saturation`"),
        "next_step": "a thin driver over the three existing scripts: N rounds of (fresh identities, one script, judge, replace "
                     "identities) at a stated rate, scaled to minutes at the same per-hour rate, clocks unchanged; restart once at the end",
        "dw": "DW-1487",
    },
}


def not_built_report(name: str) -> dict[str, Any]:
    """The JSON this story writes for a script it did NOT build: never silently missing, never a false green."""
    if name not in NOT_BUILT:
        raise KeyError(f"{name!r} is not one of this story's NOT-BUILT scripts: {sorted(NOT_BUILT)}")
    entry = NOT_BUILT[name]
    return {"script": name, "verdict": "not_built", "acceptance_criterion": entry["ac"], "reason": entry["reason"],
            "next_step": entry["next_step"], "ledger": entry["dw"]}


def restart_record(before_verdict: str | None, after_verdict: str | None) -> dict[str, Any]:
    """The one shape every "then the victim restarts" variant reports in: did the restart hand the attacker anything back (Stories
    20.14/20.15a's promise)? A regression is ONLY `before` pass and `after` not pass; anything else (both pass, both fail, `after`
    better than `before`) is not a regression by this reading."""
    regressed = before_verdict == "pass" and after_verdict not in (None, "pass")
    return {"before": before_verdict, "after": after_verdict, "survived_restart": not regressed,
            "note": (f"the restart cost the standing the first run showed (before {before_verdict!r}, after {after_verdict!r})" if regressed
                     else "no regression read from these two verdicts alone")}
