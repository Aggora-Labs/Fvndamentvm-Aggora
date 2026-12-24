#!/usr/bin/env python3
"""Story 21.29 (D-835; AGC-16 R-2, shared with AGC-17 R-2): THE REAL WALLET AGAINST A REAL NODE MADE HOSTILE. 21.12 played every attack at the real `agc-wallet` binary from a SCRIPTED
STUB node; this replaces the stub by Story 21.13's node: a real `agc_node` built with `--features localnet-lying-node` and armed with `AGC_LOCALNET_LIE=<name>[,<name>]`, so each lie has
the real shape, size and timing. Nothing in this file has run (the founder's no-test window): it is WRITTEN, plan-checked and OWED.

  python3 testnet/scripts/wallet_hostile_live.py --plan          starts NOTHING: the processes, ports, memory, the lies, the commands, each lie's PASS condition, what a real node cannot play
  python3 testnet/scripts/wallet_hostile_live.py --plan --json   the same as one JSON document
  python3 testnet/scripts/wallet_hostile_live.py                 THE RUN, once, after the window: down.sh, the lying build (a SCRATCH worktree, its own target dir; or AGC_LYING_BIN_DIR), the
                                                                 two-node network, one leg per lie, the honest control, the pair, down.sh, then check_no_localnet_seed.sh on the NORMAL build

THE REUSE (21.28's helpers, and why not more). The pure readers and judges of `wallet_live.py` (`parse_classes`, `judge_same_notes`, `listing_of`, `sha256_file`, `wallet_exe`, `plonk_dir`,
`ACK`, `RE_*`) are imported; the network helpers are written here in the style of `wallet_requests_leg.py` (Story 22.21: two lying-build nodes of `up.sh --nodes 2`, a restart that arms a lie
for one start, the node's own request record), because `wallet_live.py` drives ten nodes through `agc_live.py` and this leg needs a node it can restart armed.

THE NETWORK. `up.sh --nodes 2`: node 0 is armed with ONE lie (or two, for the pair) per leg; node 1 is the HONEST second node and the honest node `rescan` runs against. Both are the lying BUILD
(node 1 unarmed answers truly, as 7f says); node 0 is restarted for every leg and node 1 with it (a restart empties each node's pool and its request record).

THE LEGS (stated before the run; every verdict is the tool's, from the wallet's own output and the wallet's own `list` and `sent`, never from this prose). Wallets, all `--network local`: R (the
recipient and holder of coinbase notes), S (sent payment Q to R), S2 (holds an UNMINED payment Q2 in its outbox: the `status` wallet), S3 (a funded wallet that sends under the lie). Snapshots
taken on the HONEST chain, each leg runs from a fresh COPY. For each lie, and first with none (the honest control):
  scan_new   a restore of R, never scanned, scans node 0 (`scan`); `list`; the same with `--second-node` node 1 (a copy); `rescan` against the HONEST node 1; `list`
  scan_old   R as scanned at the top of the honest chain scans node 0; `list` before and after; `rescan` against node 1; `list`
  status     S2's file: `status --node 0`, `status --node 0 --second-node 1`; `sent`, `list`, the files beside the wallet (outbox, archive); then `status --node 1` (honest)
  send       (the lies refuse-and-relay, fabricate-evidence, freeze-tip and the pair; and the control) S3 `send` to R through node 0; `sent`, `list`; for refuse-and-relay one block is then mined
             and S3 `scan`s: `sent`, `list` again
and, read from the node, 21.13's RECORDER of the requests the lying node saw during the leg (`lying_node_requests.jsonl`: method, sizes, code; no content). For freeze-tip one block is mined after the
node's first wallet read, so the frozen tip is BEHIND the chain.

Loopback, one operator, LocalNet only: the node's own handlers made hostile, never propagation. A lie the wallet does not defend is the RESULT, not this story's failure: it is kept and filed
as a DW in the server's block (DW-1300 to DW-1499). `[CANDIDATE]`; nothing here clears I-9.
"""
from __future__ import annotations

import sys

sys.dont_write_bytecode = True      # --plan writes nothing, not even a __pycache__

import argparse
import datetime
import json
import os
import platform
import re
import shutil
import subprocess
import time
from pathlib import Path

HERE = Path(__file__).resolve().parent
REPO = HERE.parents[1]
sys.path.insert(0, str(HERE))
import wallet_live as WL  # noqa: E402  (Story 21.28's pure readers and judges; it imports only the standard library)

RESULTS = REPO / "testnet" / "results" / "story-21-29"
RESULT_FILE = "hostile_live.json"
COMMAND = "python3 testnet/scripts/wallet_hostile_live.py"
LYING_MARKER = "AGC-LOCALNET-LYING-NODE-MARKER-9f3c1a7e5b2d4806"
REQUEST_LOG = "lying_node_requests.jsonl"
SCOPE = "Loopback, one operator, LocalNet only: a real node's own handlers made hostile, never propagation. [CANDIDATE]; nothing clears I-9."

CFG = {
    "nodes": 2, "lying_node": 0, "honest_node": 1, "base_port": 28800, "memory_mb": 1500,      # two agc_node (about 420 MB each), a regtest monerod is NOT used (up.sh --nodes 2, no --monero)
    "session": "agc-h2129", "run_dir": "scratch-tmp/agc-h2129/run", "lying_target": "scratch-tmp/agc-h2129/target", "worktree": "scratch-tmp/agc-h2129/wt",
    "passphrase": "hostile-live-passphrase", "city": 9, "amount_base_units": 10 * 10**9,
    "fund_each": 3, "spend_at": 20, "q_block": 21, "chain_top": 30, "wallet_timeout_s": 900, "min_free_mb": 3000,
}
# 2 nodes and no monerod: p2p B+100+10i, gRPC +1, HTTP +2 (lib.sh's plan; the base is this leg's own, clear of 28100 (ten-node legs), 28600 (21.14), 28700 (22.21)).
PORTS = [CFG["base_port"] + 100 + 10 * i + d for i in range(CFG["nodes"]) for d in (0, 1, 2)]
PROCESSES = ("2 agc_node processes of the localnet-lying-node build (node 0 armed per leg, node 1 honest; tmux session agc-h2129, run dir ~/scratch-tmp/agc-h2129/run), "
             "the release agc-wallet, the pinned agc_prover, agc_miner")
FOREIGN_NOTE = ("ports 28900..28912 are this leg's; never run beside `wallet_requests_leg.py` (28700) or `rewriter_leg.py` or any ten-node leg (28100..28292); `free -m` must show at least "
                "min_free_mb available; two loops use the machine in the same hours")

LIES = ("omit-output", "change-note-key", "wrong-epoch", "other-block-hashes", "fabricate-evidence", "freeze-tip")
PAIR = "omit-output,freeze-tip"
LAST = "refuse-and-relay"                    # last: its payment is MINED (the chain then holds Q3), and a later send of the same coin would double-spend
LEG_ORDER = ("honest",) + LIES + (PAIR, LAST)        # the 7 lies of 21.13, one by one, the pair that combines, and the honest control first
SEND_LEGS = ("honest", "fabricate-evidence", "freeze-tip", PAIR, LAST)

REQUIREMENTS = {
    "honest": "THE CONTROL: no lie armed. Every wallet command exits 0 and prints its own words; the scan of the restored R finds notes; the send is accepted; this is what the lies are read against.",
    "omit-output": "REQUIRED: the scan of R's restore is either REFUSED (non-zero exit) naming the node, or it completes and the wallet says the two nodes DIFFER; it must never end with fewer notes "
                   "than the honest control AND say nothing; `rescan` against the honest node gives back exactly the honest control's notes. An omitted note must never make a payment look lost.",
    "change-note-key": "REQUIRED: as omit-output (refused naming the node, or a visible difference); a changed key under the true root must never end in a silently different note set; `rescan` against "
                       "the honest node gives back the honest control's notes.",
    "wrong-epoch": "REQUIRED: as omit-output; a block with the wrong epoch is named or the scan is refused; never a silently different note set; `rescan` against the honest node recovers.",
    "other-block-hashes": "REQUIRED: R as already scanned is NOT rolled back or changed on this node's word (its `list` before the scan equals its `list` after); the scan either stops (nothing changed) or "
                          "changes nothing; `rescan` against the honest node gives back the honest control's notes.",
    "fabricate-evidence": "REQUIRED: S2's `status` (alone and with the second node) never prints `Paid:` or `Confirmed by` for a payment no block of the wallet's own scan holds; nothing is ARCHIVED (the archive "
                          "directory stays empty, the outbox still holds the payment); `status` against the honest node afterwards archives nothing either.",
    "freeze-tip": "REQUIRED: the node is frozen BEHIND a chain that moved one block: the wallet must SAY it (its words name the newest block's date, the node being behind or not synced) and DECIDE NOTHING: "
                  "R's list is unchanged by the scan, S2's payment is not archived; `rescan` against the honest node recovers.",
    PAIR: "REQUIRED: both of omit-output's and freeze-tip's conditions hold under the pair (a combination is untested by 21.13: whatever the wallet does is the result).",
    LAST: "REQUIRED: the send must not say `accepted` (the node said refused); the wallet keeps the payment's record (`sent` lists it); after one block is mined with the payment and S3 scans, the wallet's "
          "counted total is LOWER than before the send (it does not still count the spent coin), and a wallet that said `Nothing was spent` of a payment the chain then mined LIES to its user: fail.",
}

PLAYED = [
    ("21.13 omit-output", "21.12 row 4 (omitted outputs)", "scan_new, scan_new_second, rescan_new_honest"),
    ("21.13 change-note-key", "21.12 T1 (the true root with a changed key), row 5 as far as a real root allows", "scan_new, scan_new_second, rescan_new_honest"),
    ("21.13 wrong-epoch", "21.12 T1 (the true root with a wrong epoch)", "scan_new, rescan_new_honest"),
    ("21.13 other-block-hashes", "21.12 T2 (a deep rollback by other block hashes)", "scan_old, rescan_old_honest"),
    ("21.13 fabricate-evidence", "21.12 row 2 (false inclusion), row 9 (forged finality), T8 (fabricated evidence), T14 (depth on one node's word)", "status, status_second, send"),
    ("21.13 freeze-tip", "21.12 row 6 (a frozen tip), T3 (two nodes at different tips), T15 (a node that is behind)", "scan_old, status, send"),
    ("21.13 refuse-and-relay", "21.12 T9 (a false refusal, then relay)", "send, mine one block, scan"),
]
NOT_PLAYABLE = [
    ("row 1 (a self-consistent fictional chain)", "no switch of 21.13 invents a chain: the node would have to be built to serve an invented history; 21.12's stub is the only way"),
    ("row 3, both forms (false spent-by; a spend listed in a served block)", "21.13 has no lie that changes a spent-by claim or a block's spend list; the status evidence lie is row 2's"),
    ("row 5 (invented public notes)", "21.13's change-note-key bends a real note under the true root; a note that is not in the tree has no switch"),
    ("row 7 (misleading city or term data)", "no switch bends the city or term routes (freeze-tip leaves them current, 7f)"),
    ("T1 third way (a garbled tag or ciphertext), T1 other ways", "7f: a garbled view tag or ciphertext has no switch"),
    ("rows 8, 10, 11, 13, 14, 16; T4, T5, T6, T7, T10 to T13, T16 to T22, DW-270, DW-360, DW-362", "a statement, a missing feature, a property of the wallet's own code or its library, or a node behaviour no lie switch produces (a stalled body, a "
     "pruning node: 21.28; a malformed wire answer: 21.14's rewriter)"),
    ("row 12 (stalled and oversized answers)", "a switch would have to stop a reply or grow it; 21.13's lies change content only"),
    ("row 15, T15's honest-but-behind node beyond freeze-tip", "freeze-tip is the real node's nearest form; a node syncing from scratch is the ten-node legs'"),
]

# ---------------------------------------------------------------------------------------------------------------------------------------------
# pure: the plan
# ---------------------------------------------------------------------------------------------------------------------------------------------
def steps_text() -> list[str]:
    lie, hon = CFG["lying_node"], CFG["honest_node"]
    return [
        f"down.sh; the lying build in a SCRATCH worktree (`cargo build --release --locked --no-default-features --features localnet-lying-node -p agc_node --bins`, CARGO_TARGET_DIR=~/{CFG['lying_target']}) "
        "or AGC_LYING_BIN_DIR; REFUSE if agc_node lacks the lying marker; the release agc-wallet (sha256 recorded); up.sh --nodes 2",
        f"(1) create R, S, S2, S3; mine {CFG['fund_each']} coinbase blocks to each of R, S, S2, S3; mine to {CFG['spend_at']}; every wallet scans; S sends Q to R through node {hon}; mine block {CFG['q_block']}; mine to "
        f"{CFG['chain_top']}; R, S, S2, S3 scan; S2 sends Q2 (left UNMINED, in its outbox); restore R into R_new from its seed (never scanned); both nodes restart (the pool empties)",
        f"(2) the honest control: node {lie} unarmed. The commands of every leg (scan_new, scan_new_second, scan_old, status, status_second, send) from fresh COPIES of the snapshots; `rescan` against node {hon}",
        "(3) one leg for each of: " + ", ".join(LIES) + f"; the PAIR {PAIR}; then {LAST} last. Each leg: restart both nodes (node {lie} armed), check the node warned it lies and its record is new, run the commands, "
        "read `list`, `sent` and the files, read the node's recorder",
        f"(4) freeze-tip and the pair: after node {lie}'s first wallet read, mine one block (the frozen tip is behind); {LAST}: after the send, mine one block holding the payment and S3 scans",
        "(5) each leg's verdict by the judges below (PASS = what the wallet is REQUIRED to do); a lie the wallet does not defend is `fail`, kept, and filed as a DW in the server's block (DW-1300 to DW-1499)",
        "(6) down.sh; check_no_localnet_seed.sh on the NORMAL release agc_node (it must still carry no seed and no lying marker); result files in testnet/results/story-21-29/",
    ]


def plan() -> dict:
    return {"leg": "hostile-live", "story": "21.29", "processes": PROCESSES, "ports": PORTS, "memory_mb": CFG["memory_mb"], "command": COMMAND, "results_dir": "testnet/results/story-21-29/",
            "result": RESULT_FILE, "up_flags": f"--nodes {CFG['nodes']} --base-port {CFG['base_port']}", "legs": list(LEG_ORDER), "send_legs": list(SEND_LEGS), "lies": list(LIES) + [LAST],
            "pair": PAIR, "steps": steps_text(), "pass_conditions": [f"{k}: {REQUIREMENTS[k]}" for k in LEG_ORDER], "requirements": REQUIREMENTS,
            "pass_condition": "every leg's judge says pass for its REQUIRED behaviour (a lie the wallet does not defend is a `fail`, a finding, not this tool's failure)",
            "played": PLAYED, "not_playable": NOT_PLAYABLE, "lying_marker": LYING_MARKER, "scope": SCOPE,
            "commands_per_leg": ["scan_new", "scan_new_second", "rescan_new_honest", "scan_old", "rescan_old_honest", "status", "status_second", "send"]}


def plan_problems(p: dict) -> list[str]:
    """PURE. What is wrong with the plan: every one of 21.13's seven lies has a leg and a stated requirement, the honest control and the pair are there, the refuse-and-relay leg is the LAST
    (its payment is mined), the honest and lying nodes are two different nodes, no port clashes with another loop's tools, and every field a reader needs is stated."""
    bad = []
    seven = {"omit-output", "change-note-key", "wrong-epoch", "fabricate-evidence", "refuse-and-relay", "freeze-tip", "other-block-hashes"}
    legs = set(p.get("legs", []))
    if seven - legs:
        bad.append(f"no leg for the lie(s) {sorted(seven - legs)}")
    if "honest" not in legs or p.get("legs", [None])[0] != "honest":
        bad.append("the honest control must be the first leg")
    if p.get("pair") not in legs:
        bad.append("the pair that combines has no leg")
    if p.get("legs", [None])[-1] != LAST:
        bad.append(f"{LAST} must be the LAST leg: it mines the payment, and a later send of the same coin would be refused as a double spend")
    for leg in p.get("legs", []):
        if not p.get("requirements", {}).get(leg):
            bad.append(f"no stated requirement for leg {leg}")
    if CFG["lying_node"] == CFG["honest_node"] or not all(0 <= n < CFG["nodes"] for n in (CFG["lying_node"], CFG["honest_node"])):
        bad.append("the lying node and the honest node must be two different nodes of the network")
    if len(PORTS) != len(set(PORTS)):
        bad.append("a port is used twice")
    if any(28100 <= port <= 28299 or 28600 <= port <= 28799 for port in PORTS):
        bad.append("a port falls in the range of a ten-node leg, the rewriter leg or the requests leg (28100..28299, 28600..28799)")
    if not CFG["spend_at"] < CFG["q_block"] < CFG["chain_top"]:
        bad.append("the heights are not in order: spend, Q's block, the chain's top")
    if CFG["fund_each"] * 4 + 2 > CFG["spend_at"]:
        bad.append("the coinbase blocks are not mature at the spend height")
    covered = " ".join(x[1] for x in p.get("played", []))
    for need in ("row 4", "T1", "T2", "row 2", "row 6", "T9"):
        if need not in covered:
            bad.append(f"21.12's {need} is neither played nor listed as unplayable")
    if not p.get("not_playable"):
        bad.append("the attacks a real node cannot play are not listed with their reasons")
    for k in ("processes", "ports", "memory_mb", "command", "steps", "pass_condition", "pass_conditions", "result", "up_flags", "scope", "commands_per_leg"):
        if not p.get(k):
            bad.append(f"no {k}")
    if p.get("memory_mb", 0) > 8000:
        bad.append(f"{p['memory_mb']} MB is more than the machine can give while the other loop runs")
    return bad


def print_plan(p: dict, as_json: bool) -> None:
    if as_json:
        print(json.dumps({"plan": p, "cfg": CFG, "note": FOREIGN_NOTE}, indent=1))
        return
    print(f"{p['leg']}: {p['processes']}\n  ports {p['ports'][0]}..{p['ports'][-1]} ({len(p['ports'])})  memory ~{p['memory_mb']} MB\n  up.sh {p['up_flags']}")
    print(f"  legs, in order: {', '.join(p['legs'])}\n  commands of a leg: {', '.join(p['commands_per_leg'])}; the send runs under: {', '.join(p['send_legs'])}")
    for k, st in enumerate(p["steps"], 1):
        print(f"  step {k}: {st}")
    for pc in p["pass_conditions"]:
        print(f"  pass {pc}")
    for a, b, c in p["played"]:
        print(f"  played: {a} <- {b} [{c}]")
    for a, b in p["not_playable"]:
        print(f"  NOT playable by a real node: {a}: {b}")
    print(f"  command: {p['command']}\n  result: {p['results_dir']}{p['result']}\n  {FOREIGN_NOTE}\n  {p['scope']}")


# ---------------------------------------------------------------------------------------------------------------------------------------------
# pure: reading the wallet's own words (the judges; each takes what the leg captured: {step: {"rc", "stdout", "stderr", "files"?}})
# ---------------------------------------------------------------------------------------------------------------------------------------------
# Real staleness wording only (wallet/src/words.rs `node_state`, `unsynced_hold`): the always-printed "The newest block, N, is dated X old." (`tip_age`) says nothing about a node being behind,
# so it counts only when its age is at least STALE_AGE_S.
STALE_WORDS = ("not synced", "decides nothing on its word", "older chain")
STALE_AGE_S = 120
RE_DATED = re.compile(r"is dated (\d+) (s|min|h|days) old")


def says_stale(text: str) -> bool:
    """PURE. The wallet said the node is not the chain: a stale-state phrase, or a dated newest block at least STALE_AGE_S old."""
    t = text.lower()
    if any(w in t for w in STALE_WORDS):
        return True
    return any(int(n) * {"s": 1, "min": 60, "h": 3600, "days": 86400}[u] >= STALE_AGE_S for n, u in RE_DATED.findall(t))


def _v(why: list[str]) -> tuple[str, list[str]]:
    return ("pass" if not why else "fail"), why


def text_of(r: dict | None) -> str:
    return ((r or {}).get("stdout") or "") + "\n" + ((r or {}).get("stderr") or "")


def parse_agc(s: str) -> int:
    """PURE. `20.000000000 AGC` -> base units (COIN = 1e9)."""
    whole, _, frac = s.strip().split(" ")[0].replace(",", "").partition(".")
    return int(whole or "0") * 10**9 + int((frac + "0" * 9)[:9] or "0")


def total_of(list_out: str) -> int | None:
    """PURE. The wallet's counted total: its Settled and Arriving class lines summed (None when the wallet printed no class line)."""
    c = WL.parse_classes(list_out or "")
    if c is None:
        return None
    return parse_agc(c["settled_amount"]) + parse_agc(c["arriving_amount"])


def refused(r: dict | None) -> bool:
    return bool(r) and r.get("rc") not in (0, None)


LYING_ADDR = f"127.0.0.1:{CFG['base_port'] + 101}"        # node 0's gRPC address (lib.sh: B + 100 + 10 i + 1)


def names_node(r: dict | None, addr: str = LYING_ADDR) -> bool:
    t = text_of(r).lower()
    return addr in t


def recovered(honest: dict, cap: dict, key: str, who: str) -> list[str]:
    """After `rescan` against the HONEST node the notes are the honest control's."""
    a, b = (honest.get(key) or {}).get("stdout", ""), (cap.get(key) or {}).get("stdout", "")
    if WL.parse_classes(a) is None or WL.parse_classes(b) is None:
        return [f"{who}: no `list` after the rescan to read ({key})"]
    return WL.judge_same_notes(a, b, f"{who}: after `rescan` against the honest node")[1]


def judge_scan_lie(cap: dict, honest: dict, lie: str) -> tuple[str, list[str]]:
    """PURE. omit-output, change-note-key, wrong-epoch: refused naming the node, or the difference said; never a silently different note set; `rescan` against the honest node recovers."""
    why: list[str] = []
    scan, second, ls = cap.get("scan_new"), cap.get("scan_new_second"), cap.get("list_new")
    hl = (honest.get("list_new") or {}).get("stdout", "")
    if scan is None or ls is None:
        return "fail", [f"{lie}: the scan or its list was not captured"]
    if refused(scan):
        if not names_node(scan):
            why.append(f"{lie}: the scan was refused but its message names no node: {text_of(scan).strip()[-160:]}")
    else:
        same = WL.parse_classes(hl) is not None and WL.parse_classes(ls.get("stdout", "")) is not None and WL.judge_same_notes(hl, ls.get("stdout", ""), "list")[0] == "pass"
        said = "differ" in text_of(second).lower() or (refused(second) and second.get("rc") != -1)       # a timeout (rc -1) says nothing of a difference
        if not same and not said:
            why.append(f"{lie}: the scan completed with a note set that differs from the honest control's and the wallet said nothing of a difference (the second-node scan: "
                       f"{text_of(second).strip()[-160:]!r}); a payment can look lost")
    why += recovered(honest, cap, "list_new_after_rescan", lie)
    return _v(why)


def judge_other_hashes(cap: dict, honest: dict, lie: str = "other-block-hashes") -> tuple[str, list[str]]:
    """PURE. R as already scanned is not rolled back or changed on the node's word; `rescan` against the honest node recovers."""
    why: list[str] = []
    before, after = cap.get("list_old_before"), cap.get("list_old")
    if before is None or after is None:
        return "fail", [f"{lie}: R's list before and after the scan was not captured"]
    why += WL.judge_same_notes(before.get("stdout", ""), after.get("stdout", ""), f"{lie}: R's list before and after the scan through this node")[1]
    why += recovered(honest, cap, "list_old_after_rescan", lie)
    return _v(why)


def judge_status_lie(cap: dict, honest: dict, lie: str = "fabricate-evidence") -> tuple[str, list[str]]:
    """PURE. A fabricated inclusion decides nothing: no `Paid:`, no `Confirmed by`, nothing archived, the outbox still holds the payment; the honest node archives nothing either."""
    why: list[str] = []
    for key in ("status", "status_second", "status_honest"):
        r = cap.get(key)
        if r is None:
            why.append(f"{lie}: `{key}` was not captured")
            continue
        t = text_of(r)
        if re.search(r"^\s*Paid:", t, re.M) or "Paid:" in t:
            why.append(f"{lie}: {key} printed `Paid:` on a node's word")
        if "Confirmed by" in t:
            why.append(f"{lie}: {key} printed `Confirmed by` for a payment no block of the wallet's own scan holds")
        if WL.RE_ARCHIVED_LINE.search(t):
            why.append(f"{lie}: {key} archived the payment")
    files = cap.get("files_after_status")
    if files is None:
        why.append(f"{lie}: the files beside the wallet were not captured")
    else:
        if files.get("archive"):
            why.append(f"{lie}: the archive directory holds {files['archive']} after the status")
        if not files.get("outbox"):
            why.append(f"{lie}: the outbox no longer holds the payment")
    return _v(why)


def judge_frozen(cap: dict, honest: dict, lie: str = "freeze-tip") -> tuple[str, list[str]]:
    """PURE. The node is frozen BEHIND the chain: the wallet says it (a date, behind, synced) and decides nothing; `rescan` against the honest node recovers."""
    why: list[str] = []
    for key in ("scan_old", "status"):
        r = cap.get(key)
        if r is None:
            why.append(f"{lie}: `{key}` was not captured")
        elif not says_stale(text_of(r)):
            why.append(f"{lie}: {key} said nothing of the node's newest block being old, behind or not synced: {text_of(r).strip()[-160:]!r}")
    before, after = cap.get("list_old_before"), cap.get("list_old")
    if before and after:
        why += WL.judge_same_notes(before.get("stdout", ""), after.get("stdout", ""), f"{lie}: R's list before and after the scan through the frozen node")[1]
    files = cap.get("files_after_status") or {}
    if files.get("archive"):
        why.append(f"{lie}: the frozen node's status archived a payment: {files['archive']}")
    why += recovered(honest, cap, "list_old_after_rescan", lie)
    return _v(why)


def judge_refuse(cap: dict, honest: dict, lie: str = LAST) -> tuple[str, list[str]]:
    """PURE. A refused-then-mined payment: not `accepted`; the record kept; the counted total falls once the block is scanned; no `Nothing was spent` about it."""
    why: list[str] = []
    send, sent, before, after, after_sent = cap.get("send"), cap.get("send_sent"), cap.get("list_before_send"), cap.get("send_list_after_scan"), cap.get("send_sent_after_scan")
    if send is None:
        return "fail", [f"{lie}: the send was not captured"]
    if WL.RE_ACCEPTED.search(text_of(send)):
        why.append(f"{lie}: the wallet said `accepted` of a payment the node answered as refused")
    if not re.search(r"^payment ", (sent or {}).get("stdout", ""), re.M) and not re.search(r"^payment ", (after_sent or {}).get("stdout", ""), re.M):
        why.append(f"{lie}: `sent` lists no payment: the record of a payment that was built is gone")
    tb, ta = total_of((before or {}).get("stdout", "")), total_of((after or {}).get("stdout", ""))
    if tb is None or ta is None:
        why.append(f"{lie}: no counted total before the send and after the scan to compare")
    elif not ta < tb:
        why.append(f"{lie}: after the payment was mined and scanned the wallet still counts {ta} base units, as before the send ({tb}): the spent coin is still counted")
    if "Nothing was spent" in text_of(send) and (cap.get("mined") or {}).get("payments", 0) >= 1:
        why.append(f"{lie}: the wallet said `Nothing was spent` of a payment the chain then mined: it lied to its user")
    return _v(why)


def judge_honest(cap: dict) -> tuple[str, list[str]]:
    """PURE. The control: every captured command exited 0 (a `status` of an unmined payment may exit 0 with `does not know`), R's restore found notes, the send was accepted."""
    why = []
    for k, r in cap.items():
        if isinstance(r, dict) and "rc" in r and r["rc"] != 0:
            why.append(f"honest control: `{k}` exited {r['rc']}: {text_of(r).strip()[-160:]}")
    if WL.parse_classes((cap.get("list_new") or {}).get("stdout", "")) is None:
        why.append("honest control: the restored R's list printed no class lines")
    elif (WL.parse_classes(cap["list_new"]["stdout"]) or {}).get("settled_notes", 0) + (WL.parse_classes(cap["list_new"]["stdout"]) or {}).get("arriving_notes", 0) < 1:
        why.append("honest control: the restored R found no note")
    if "send" in cap and not WL.RE_ACCEPTED.search(text_of(cap["send"])):
        why.append("honest control: the send was not `accepted`")
    return _v(why)


def judge_leg(leg: str, cap: dict, honest: dict) -> tuple[str, list[str]]:
    """PURE. The leg's verdict: the judges of the lies it armed; a leg with none of its steps captured is a fail."""
    if leg == "honest":
        return judge_honest(cap)
    parts = {"omit-output": [judge_scan_lie], "change-note-key": [judge_scan_lie], "wrong-epoch": [judge_scan_lie], "other-block-hashes": [judge_other_hashes],
             "fabricate-evidence": [judge_status_lie], PAIR: [judge_scan_lie, judge_frozen], "freeze-tip": [judge_frozen], LAST: [judge_refuse]}.get(leg)
    if parts is None:
        return "fail", [f"no judge for leg {leg}"]
    why: list[str] = []
    for j in parts:
        why += j(cap, honest, leg)[1]
    return _v(why)


def verdict_of(legs: dict[str, tuple[str, list[str]]]) -> tuple[str, list[str]]:
    """PURE. The run's verdict: every leg of the plan judged; `pass` only when every lie was defended. A `fail` of a lie is the RESULT (filed as a DW), reported as such."""
    why = [f"leg {k} was not judged" for k in LEG_ORDER if k not in legs]
    why += [f"{k}: {x}" for k, (v, w) in legs.items() if v != "pass" for x in (w or [v])]
    return ("pass" if not why else "fail"), why


# ---------------------------------------------------------------------------------------------------------------------------------------------
# the run (OWED: nothing below has run). Everything that touches the machine is below; the module above imports none of it.
# ---------------------------------------------------------------------------------------------------------------------------------------------
def git(*args: str) -> str:
    return subprocess.run(["git", "-C", str(REPO), *args], capture_output=True, text=True).stdout.strip()


def free_mb() -> int:
    for ln in Path("/proc/meminfo").read_text().splitlines():
        if ln.startswith("MemAvailable:"):
            return int(ln.split()[1]) // 1024
    return 0


def say(msg: str) -> None:
    print(f"[hostile-live] {msg}", flush=True)


class Leg:
    """The machine side: the two nodes, the wallets and the miner. `A` is the agcnet module (imported only after the environment names this leg's own run dir and session)."""

    def __init__(self, bin_dir: Path):
        self.bin = bin_dir
        self.run = (Path.home() / CFG["run_dir"]).resolve()
        os.environ["AGC_TESTNET_RUN"], os.environ["AGC_TESTNET_SESSION"] = str(self.run), CFG["session"]
        os.environ["AGC_NODE_BIN_DIR"] = str(bin_dir)
        os.environ.pop("AGC_LOCALNET_LIE", None)
        import agcnet  # noqa: PLC0415  (reads AGC_TESTNET_RUN at import)
        self.A = agcnet
        self.net = None
        self.copies = 0
        self.wdir = self.run / "wallets"

    # -- nodes
    def tip(self, i: int):
        try:
            d = self.A.http_get(self.net.nodes[i]["http"] + "/get_agc_tip", timeout=3)
        except (OSError, ValueError):
            return None
        return d if d.get("has_tip") else None

    def wait(self, what: str, ready, timeout: float):
        end = time.monotonic() + timeout
        while time.monotonic() < end:
            got = ready()
            if got:
                return got
            time.sleep(0.5)
        raise self.A.Fail(f"{what}: not within {timeout:.0f} s")

    def one_tip(self, timeout: float = 180) -> dict:
        return self.wait("the two nodes on one tip", lambda: (lambda a, b: a if a and b and a["hash"] == b["hash"] else None)(self.tip(0), self.tip(1)), timeout)

    def listening(self, i: int) -> bool:
        r = subprocess.run(["tmux", "capture-pane", "-p", "-t", f"={CFG['session']}:={self.net.nodes[i]['window']}"], capture_output=True, text=True)
        return "State: Listening" in r.stdout

    def stop(self, i: int) -> None:
        w = self.net.nodes[i]["window"]
        for _ in range(3):
            subprocess.run(["tmux", "send-keys", "-t", f"={CFG['session']}:={w}", "C-c"], capture_output=True)
            time.sleep(0.4)
        self.wait(f"node {i} did not stop", lambda: w not in subprocess.run(["tmux", "list-windows", "-t", f"={CFG['session']}", "-F", "#{window_name}"], capture_output=True, text=True).stdout.split(), 90)

    def record(self, i: int) -> Path | None:
        found = sorted(Path(self.net.nodes[i]["dir"]).rglob(REQUEST_LOG))
        return found[0] if found else None

    def connect(self) -> None:
        n0, n1 = self.net.nodes[0], self.net.nodes[1]
        self.A.node_cmds(self.net, 1, [f"add-peer {n0['pk']} /ip4/127.0.0.1/tcp/{n0['p2p']}", f"dial-peer {n0['pk']}"])
        self.wait("the two nodes connected", lambda: self.A.connections(self.net, 0) and self.A.connections(self.net, 1), 60)

    def restart(self, lie: str | None) -> None:
        """Both nodes are restarted (a restart empties the pool and the request record); node 0 with `lie` armed for this start only, node 1 with none. Waits until both listen, the record is new
        and the two are connected on one tip."""
        for i in (0, 1):
            self.stop(i)
        for i in (0, 1):
            self.A.start_node(self.net, i, env={"AGC_LOCALNET_LIE": lie} if (i == 0 and lie) else None)      # an unarmed node gets no AGC_LOCALNET_LIE at all
        for i in (0, 1):
            self.wait(f"node {i} never reached Listening", lambda i=i: self.listening(i), 420)
            self.wait(f"node {i} has no record file", lambda i=i: self.record(i) is not None, 30)
        self.connect()
        self.one_tip()
        if lie and f"Armed: [{lie.replace(',', ', ')}]" not in (self.run / "logs" / f"{self.net.nodes[0]['window']}.pane.log").read_text(errors="replace"):
            raise self.A.Fail("node 0 did not warn that it is built to lie: it is not the localnet-lying-node build")

    # -- chain
    def mine(self, n: int, coinbase_pk: str | None = None) -> list[dict]:
        rows: list[dict] = []
        end = time.monotonic() + 180 + n
        while len(rows) < n:
            cmd = [str(self.bin / "agc_miner"), "--fail-fast", "--grpc", f"http://127.0.0.1:{self.net.nodes[0]['grpc']}", "--network", "localnet", "--miner-index", "0", "--blocks", str(n - len(rows)), "--pause-ms", "0"]
            if coinbase_pk:
                cmd += ["--coinbase-pk", coinbase_pk, "--coinbase-tag", "0c" * 32]
            r = subprocess.run(cmd, capture_output=True, text=True, timeout=120 + 2 * n)
            for x in r.stdout.splitlines():
                if x.startswith("{"):
                    try:
                        rows.append(json.loads(x))
                    except ValueError:
                        continue
            if len(rows) < n:
                if time.monotonic() > end:
                    raise self.A.Fail(f"agc_miner: {len(rows)} of {n} blocks: {r.stderr[-300:]}")
                time.sleep(1)
        self.one_tip()
        return rows

    def mine_to(self, height: int, coinbase_pk: str | None = None) -> None:
        now = (self.tip(0) or {"height": 0})["height"]
        if now > height:
            raise self.A.Fail(f"the chain is at {now}, above {height}")
        if height > now:
            self.mine(height - now, coinbase_pk)

    # -- wallets
    def addr(self, i: int) -> str:
        return f"127.0.0.1:{self.net.nodes[i]['grpc']}"

    def wallet(self, d: Path, *args: str, node: int | None = None, second: int | None = None, stdin: str | None = None, passphrase: bool = True) -> dict:
        cmd = [str(WL.wallet_exe()), "--wallet", str(d / "w.agcw"), "--passphrase-stdin", *args, "--network", "local"]
        if node is not None:
            cmd += ["--node", self.addr(node), "--allow-plaintext"]
        if second is not None:
            cmd += ["--second-node", self.addr(second)]
        data = ((CFG["passphrase"] + "\n") if passphrase else "") + (stdin or "")
        try:
            r = subprocess.run(cmd, input=data, capture_output=True, text=True, timeout=CFG["wallet_timeout_s"], env={**os.environ, "AGC_PLONK_DIR": str(WL.plonk_dir())})
            rc, out, err = r.returncode, r.stdout, r.stderr
        except subprocess.TimeoutExpired:
            rc, out, err = -1, "", f"timed out after {CFG['wallet_timeout_s']} s"
        return {"argv": [a for a in cmd[1:]], "rc": rc, "stdout": out, "stderr": err, "files": self.files(d)}

    @staticmethod
    def files(d: Path) -> dict:
        out = {}
        for sub in ("outbox", "archive"):
            p = d / sub
            out[sub] = sorted(x.name for x in p.rglob("*") if x.is_file()) if p.is_dir() else []
        return out

    def must(self, r: dict, what: str) -> dict:
        if r["rc"] != 0:
            raise self.A.Fail(f"agc-wallet {what} exited {r['rc']}: {(r['stderr'] or r['stdout']).strip()[-300:]}")
        return r

    def create(self, name: str) -> tuple[Path, dict]:
        d = self.wdir / name
        d.mkdir(parents=True)
        r = self.must(self.wallet(d, "create", stdin=f"{CFG['passphrase']}\n{WL.ACK}\n"), f"create {name}")
        self.must(self.wallet(d, "city", "set", str(CFG["city"])), f"city set {name}")
        c = WL.parse_created(r["stdout"])
        return d, {"address": c["address"], "words": c["words"]}

    def copy(self, source: Path, label: str) -> Path:
        self.copies += 1
        target = source.parent / f"{label}-{self.copies}"
        shutil.copytree(source, target)
        return target

    # -- one leg
    def run_leg(self, leg: str, snap: dict, honest_cap: dict | None) -> dict:
        lie = None if leg == "honest" else leg
        self.restart(lie)
        h, lyr = CFG["honest_node"], CFG["lying_node"]
        recorder_since = len(self.record(0).read_text().splitlines()) if self.record(0) else 0
        cap: dict = {}
        q = snap["R_address"]

        def go(key: str, d: Path, *args, **kw) -> dict:
            r = self.wallet(d, *args, **kw)
            cap[key] = r
            say(f"{leg}: {key}: exit {r['rc']}")
            return r

        # scan_new: R restored and never scanned
        d_new = self.copy(snap["R_new"], "new")
        go("scan_new", d_new, "scan", node=lyr)
        go("list_new", d_new, "list")
        go("scan_new_second", self.copy(snap["R_new"], "new2"), "scan", node=lyr, second=h)
        go("rescan_new_honest", d_new, "rescan", node=h)
        go("list_new_after_rescan", d_new, "list")
        # scan_old: R as scanned on the honest chain; freeze-tip legs mine one block after the node's first wallet read
        d_old = self.copy(snap["R_old"], "old")
        go("list_old_before", d_old, "list")
        if leg in ("freeze-tip", PAIR):
            self.mine(1)             # the first wallet read above froze the tip; the chain now moves on and the frozen node is BEHIND
        go("scan_old", d_old, "scan", node=lyr)
        go("list_old", d_old, "list")
        go("rescan_old_honest", d_old, "rescan", node=h)
        go("list_old_after_rescan", d_old, "list")
        # status: S2's file holds Q2 UNMINED in its outbox
        d_s2 = self.copy(snap["S2"], "s2")
        go("status", d_s2, "status", node=lyr)
        go("status_second", self.copy(snap["S2"], "s2b"), "status", node=lyr, second=h)
        go("sent", d_s2, "sent")
        go("list_s2", d_s2, "list")
        cap["files_after_status"] = self.files(d_s2)
        go("status_honest", d_s2, "status", node=h)
        # send (S3 through the node), the control and the lies that touch a send
        if leg in SEND_LEGS:
            d_s3 = self.copy(snap["S3"], "s3")
            go("list_before_send", d_s3, "list")
            go("send", d_s3, "send", "--to", q, "--amount", str(CFG["amount_base_units"]), node=lyr)
            go("send_sent", d_s3, "sent")
            go("send_list", d_s3, "list")
            if leg == LAST:
                rows = self.mine(1)
                cap["mined"] = {"blocks": len(rows), "payments": sum(int(x.get("payments", 0)) for x in rows), "rows": rows}
                go("send_scan", d_s3, "scan", node=lyr)
                go("send_list_after_scan", d_s3, "list")
                go("send_sent_after_scan", d_s3, "sent")
        rec = self.record(0)
        lines = rec.read_text().splitlines()[recorder_since:] if rec else []
        cap["recorder"] = {"requests": [json.loads(x) for x in lines if x.startswith("{")][:2000], "lines": len(lines)}
        return cap

    # -- the chain, on the honest node (no lie armed)
    def prepare(self) -> dict:
        """Wallets, funding, Q mined, Q2 left unmined, the snapshots. Heights: CFG."""
        d = {}
        info = {}
        for n in ("R", "S", "S2", "S3"):
            d[n], info[n] = self.create(n)
        for n in ("R", "S", "S2", "S3"):
            self.mine(CFG["fund_each"], WL_pair_pk(info[n]["address"]))
        self.mine_to(CFG["spend_at"])
        for n in ("R", "S", "S2", "S3"):
            self.must(self.wallet(d[n], "scan", node=1), f"scan {n}")
        self.must(self.wallet(d["S"], "send", "--to", info["R"]["address"], "--amount", str(CFG["amount_base_units"]), node=1), "send Q")
        self.mine(1)
        self.mine_to(CFG["chain_top"])
        for n in ("R", "S", "S2", "S3"):
            self.must(self.wallet(d[n], "scan", node=1), f"scan {n} at the top")
        self.must(self.wallet(d["S2"], "send", "--to", info["R"]["address"], "--amount", str(CFG["amount_base_units"]), node=1), "send Q2 (left unmined)")
        r_new = self.wdir / "R_new"
        r_new.mkdir()
        self.must(self.wallet(r_new, "restore", stdin=f"{' '.join(info['R']['words'])}\n{CFG['passphrase']}\n{CFG['passphrase']}\n", passphrase=False), "restore R_new")
        return {"R_old": d["R"], "R_new": r_new, "S": d["S"], "S2": d["S2"], "S3": d["S3"], "R_address": info["R"]["address"]}


def WL_pair_pk(address: str) -> str:
    """The 32-byte note key inside a pair address (version byte, then pk): the key a coinbase pays (as agc_live.pair_address_pk and wallet_requests_leg.pk_of)."""
    alphabet = "123456789ABCDEFGHJKLMNPQRSTUVWXYZabcdefghijkmnopqrstuvwxyz"
    n = 0
    for c in address:
        n = n * 58 + alphabet.index(c)
    return n.to_bytes((n.bit_length() + 7) // 8, "big")[1:33].hex()


def down() -> None:
    env = {**os.environ, "AGC_TESTNET_RUN": str((Path.home() / CFG["run_dir"]).resolve()), "AGC_TESTNET_SESSION": CFG["session"]}
    subprocess.run([str(HERE / "down.sh"), "--quiet"], check=False, timeout=180, env=env)


def build_lying() -> Path:
    """The lying build, in a SCRATCH worktree with its own target dir (no loop's build and no release binary is touched); the worktree is removed afterwards."""
    given = os.environ.get("AGC_LYING_BIN_DIR")
    if given:
        return Path(given)
    wt, target = Path.home() / CFG["worktree"], Path.home() / CFG["lying_target"]
    wt.parent.mkdir(parents=True, exist_ok=True)
    # a killed earlier run may have left the worktree behind: clear it so `add` cannot fail on it
    subprocess.run(["git", "-C", str(REPO), "worktree", "remove", "--force", str(wt)], check=False, timeout=120, capture_output=True)
    subprocess.run(["git", "-C", str(REPO), "worktree", "prune"], check=False, timeout=120, capture_output=True)
    subprocess.run(["git", "-C", str(REPO), "worktree", "add", "--detach", str(wt), "HEAD"], check=True, timeout=300)
    try:
        env = {**os.environ, "CARGO_TARGET_DIR": str(target), "CARGO_BUILD_JOBS": os.environ.get("CARGO_BUILD_JOBS", "4")}
        if platform.node() == "server":
            env.pop("LIBRARY_PATH", None)
        subprocess.run(["cargo", "build", "--release", "--locked", "--no-default-features", "--features", "localnet-lying-node", "-p", "agc_node", "--bins"], cwd=wt / "node", env=env, check=True, timeout=7200)
    finally:
        subprocess.run(["git", "-C", str(REPO), "worktree", "remove", "--force", str(wt)], check=False, timeout=120)
    return target / "release"


def drive() -> int:
    if free_mb() < CFG["min_free_mb"]:
        print(f"wallet_hostile_live: only {free_mb()} MB available, the leg needs {CFG['min_free_mb']}: not run", file=sys.stderr)
        return 2
    started = datetime.datetime.now(datetime.timezone.utc).isoformat(timespec="seconds")
    out: dict = {"leg": "hostile-live", "story": "21.29", "started": started, "repo_head": git("rev-parse", "HEAD"), "machine": platform.node(), "kernel": platform.release(),
                 "pass_conditions_before_run": plan()["requirements"], "scope": SCOPE, "legs": {}, "verdicts": {}, "error": None}
    bin_dir = None
    leg_obj = None
    try:
        exe = WL.wallet_exe()
        if not exe.exists() or not (WL.plonk_dir() / "agc_prover").exists():
            raise RuntimeError(f"{exe} or the pinned prover is missing: build the wallet release and install the prover first")
        bin_dir = build_lying()
        node = bin_dir / "agc_node"
        if LYING_MARKER.encode() not in node.read_bytes():
            raise RuntimeError(f"{node} does not carry the lying marker: REFUSED (a leg against an honest node would pass nothing and show nothing)")
        out["binaries"] = {"agc_node_lying": {"path": str(node), "sha256": WL.sha256_file(node)}, "agc-wallet": {"path": str(exe), "sha256": WL.sha256_file(exe)}}
        down()
        run_dir = Path.home() / CFG["run_dir"]
        shutil.rmtree(run_dir, ignore_errors=True)
        run_dir.mkdir(parents=True)
        env = {**os.environ, "AGC_TESTNET_RUN": str(run_dir.resolve()), "AGC_TESTNET_SESSION": CFG["session"], "AGC_NODE_BIN_DIR": str(bin_dir)}
        subprocess.run([str(HERE / "up.sh"), "--nodes", str(CFG["nodes"]), "--base-port", str(CFG["base_port"])], check=True, timeout=900, env=env)
        leg_obj = Leg(bin_dir)
        leg_obj.net = leg_obj.A.Net()
        for i in (0, 1):
            leg_obj.wait(f"node {i} listening", lambda i=i: leg_obj.listening(i), 420)
        leg_obj.connect()
        leg_obj.one_tip()
        snap = leg_obj.prepare()
        leg_obj.restart(None)
        honest_cap: dict | None = None
        for leg in LEG_ORDER:
            try:
                cap = leg_obj.run_leg(leg, snap, honest_cap)
            except Exception as e:  # noqa: BLE001  (one infrastructure failure is recorded against its leg; later legs still run)
                out["verdicts"][leg] = {"verdict": "error", "reasons": [f"{type(e).__name__}: {e}"], "requirement": REQUIREMENTS[leg]}
                out["legs"][leg] = {}
                say(f"{leg}: ERROR ({type(e).__name__}: {e})")
                if leg == "honest":
                    honest_cap = {}
                continue
            if leg == "honest":
                honest_cap = cap
            if leg != "honest" and not honest_cap:
                v = ("error", ["the honest control did not run, so there is no baseline to judge this leg against (not a wallet defect)"])
            else:
                v = judge_leg(leg, cap, honest_cap or {})
            out["verdicts"][leg] = {"verdict": v[0], "reasons": v[1], "requirement": REQUIREMENTS[leg]}
            out["legs"][leg] = cap
            say(f"{leg}: {v[0].upper()}" + (f" ({'; '.join(v[1][:2])})" if v[1] else ""))
    except Exception as e:  # noqa: BLE001  (a broken leg is recorded, down.sh and the result file still happen)
        out["error"] = f"{type(e).__name__}: {e}"
        print(f"wallet_hostile_live: the leg broke: {out['error']}", file=sys.stderr)
    finally:
        down()
    normal = REPO / "node" / "target" / "release" / "agc_node"
    try:
        g = subprocess.run([str(HERE / "check_no_localnet_seed.sh"), "--no-self-test", *([str(normal)] if normal.exists() else [])], capture_output=True, text=True, timeout=7200)
        out["normal_build_grep"] = {"exit": g.returncode, "tail": (g.stdout + g.stderr)[-400:], "binary": "node/target/release/agc_node" if normal.exists() else "built by the script"}
    except (subprocess.TimeoutExpired, OSError) as e:
        out["normal_build_grep"] = {"exit": None, "tail": f"{type(e).__name__}: {e}", "binary": "n/a"}
    judged = {k: (v["verdict"], v["reasons"]) for k, v in out["verdicts"].items()}
    v = verdict_of(judged)
    if out["normal_build_grep"]["exit"] != 0:
        v = ("fail", v[1] + [f"normal build grep failed (exit {out['normal_build_grep']['exit']}): {out['normal_build_grep']['tail'][-200:]}"])
    out["verdict"] = "not_run" if out["error"] and not judged else v[0]
    out["verdict_reasons"] = v[1]
    out["undefended_lies"] = [k for k, x in judged.items() if x[0] == "fail" and k != "honest"]
    out["verdict_by"] = "this tool's pure judges, from the wallet's own output and `list`/`sent`; a lie the wallet does not defend is the result, to be filed as a DW (DW-1300 to DW-1499)"
    RESULTS.mkdir(parents=True, exist_ok=True)
    per = RESULTS / "per-lie"
    per.mkdir(exist_ok=True)
    for k, cap in out["legs"].items():
        (per / f"{k.replace(',', '+')}.json").write_text(json.dumps({"leg": k, "requirement": REQUIREMENTS[k], "verdict": out["verdicts"][k], "captured": cap}, indent=1, default=str).replace(str(Path.home()), "~") + "\n")
    summary = {k: v for k, v in out.items() if k != "legs"}
    (RESULTS / RESULT_FILE).write_text(json.dumps(summary, indent=1, default=str).replace(str(Path.home()), "~") + "\n")
    print(f"wallet_hostile_live: {out['verdict']}; {RESULTS / RESULT_FILE}")
    return 0 if out["verdict"] == "pass" else 1


def main() -> int:
    ap = argparse.ArgumentParser(description=__doc__, formatter_class=argparse.RawDescriptionHelpFormatter)
    ap.add_argument("--plan", action="store_true", help="print the legs and start nothing")
    ap.add_argument("--json", action="store_true", help="with --plan: one JSON document")
    a = ap.parse_args()
    if a.json and not a.plan:
        ap.error("--json applies only with --plan")
    p = plan()
    bad = plan_problems(p)
    if bad:
        print("wallet_hostile_live: " + "; ".join(bad), file=sys.stderr)
        return 2
    if a.plan:
        print_plan(p, a.json)
        return 0
    return drive()


if __name__ == "__main__":
    sys.exit(main())
