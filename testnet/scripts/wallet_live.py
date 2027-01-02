#!/usr/bin/env python3
"""Story 21.28 (D-835; AGC-16 ten-node cell; reports R-1, R-4, R-5): THE REAL WALLET BINARY MEETS A LIVE NETWORK. `agc-wallet` itself (the release build, its sha256 recorded),
not `agc_pay`, driven against ten live nodes, every command's output kept verbatim. First runs: 2 January 2027, on one server.

  python3 testnet/scripts/wallet_live.py --plan           starts NOTHING (no process, no port, no write): prints the processes, ports, memory, the schedule and its arithmetic, the
                                                          steps with their commands and PASS conditions, and the one command that runs it
  python3 testnet/scripts/wallet_live.py --plan --json    the same as one JSON document
  python3 testnet/scripts/wallet_live.py                  THE RUN, once, after the window: down.sh, up.sh --prune 1..9 (--build), `agc_live.py wallet-live`, down.sh; the result goes to
                                                          testnet/results/story-21-28/wallet_live.json (and the leg's own result beside it, under testnet/run/results/)

WHY THIS FORM (which precedent this extends, and why). `list_activation_e2e.py` (Story 18.18) and `restart_poison_legs.py` (Story 20.23) are the precedents for a ten-node leg
with `--plan` and a planner test. This file extends 18.18's: the leg is `cmd_wallet_live` in `agc_live.py` (a thin wrapper, so it ENDS ON THE SIX LIVENESS CHECKS, Story 16.31) over
`run()` below, and this file is also its driver. The pure judges are here, so `test_wallet_live.py` (cases `story_21_28_`) shows each one red on the bad reading and green on the good
one. (`agc_live.py pair-restore`, Story 24.7b, already drives the shipped wallet for the pair-key payment and a restore, and its `pair_wallet` and funding helper are REUSED in style;
what no leg has done is the whole tour of this story: scan, send, `status` with a second node, the archive after depth, `sent`, `receipt`, `check-receipt`, a restore and `rescan`, a
node that prunes, and a reorganisation under the wallet.)

THE NETWORK. `up.sh --nodes 10 --monero regtest --prune 1,2,3,4,5,6,7,8,9`: node 0 is the ARCHIVE (A), nodes 1..9 keep a proofless record of every block below their rewind floor
(`--prune-proofs`, which is what the home preset's `prune_proofs = true` sets, Story 16.27). The HOME-PRESET node (P) is node 1; the SECOND node (B) is node 3; node C (the one
`check-receipt` asks) is node 2. ⚠️ What this network does NOT do (stated, not hidden): up.sh gives every node the MINING variant of the gRPC allow-list (a superset), not the
home preset's list of eight wallet methods (`c_base_node_b_non_mining_allow_methods.toml`); that list is pinned against the wallet's own calls by the guard test `story_21_25_`, and
this leg does not re-prove it. So "the home-preset node" here is a node that prunes as the preset makes it prune, reached on loopback as the preset's door is; the allow-list is Story 21.25's.

THE LEG (stated BEFORE any run; every verdict is the tool's, from the wallet's own output and files, never this prose). Wallets: S (the sender through the archive), T (the sender through the home-preset
pruning node: a second sender, because `status` archives EVERY payment deep enough, so the two archivings must be two wallets' to be told apart) and R (the recipient), both `--network local`, passphrase on stdin, the prover pinned (AGC_PLONK_DIR). Each step's PASS conditions are the `judge_*` functions below, quoted by `plan()`.
 (1) CREATE S, T and R (the 24 words shown, the backup skipped by the acknowledgement: the leg keeps the words to restore); FUND S, then T, with `fund` coinbase blocks each (`agc_miner --coinbase-pk`,
     the pair address's key, as `agc_live.py pair-restore` does) and mine to the first block a coinbase can be spent; S `scan`s A; S `list`s: the wallet's own class lines must
     say N = the chain's rewind cap (read from `agc_node --print-constants`, never typed), every funded note ARRIVING (found fewer than N blocks below the last block scanned) and none settled.
 (2) SEND Q0 from S to R through A (`send --details-stdin`): "accepted ... pending a block", the length of a first payment (either shape: the node prints the lengths); `status --node A
     --second-node B` BEFORE the block says the payment is pending and compares the two nodes (the second node's agreement line); mine 1 block; S `scan`s, `status` says "this payment is in
     block h0" (not yet archived: it waits for depth); R `scan`s A and finds the payment in block h0.
 (3) SEND Q0b from T to R through the HOME-PRESET pruning node P, timed so its block hb is exactly REWIND + 1 below the tip the leg ends the long mine on (the arithmetic is in
     `schedule()`: tip = ROOT_WINDOW_LEN + REWIND + 1, the first tip at which a pruning node's floor is above 0 and at which the payment's block, 1,441 blocks deep, is the LAST block below
     the floor, a pruned record on every pruning node). The leg mines there 100 blocks at a time (LocalNet's difficulty is 1 and `agc_miner` does no hashing; Story 6.4 mined 1,740 in
     this way), one tip each time.
 (4) AT DEPTH, ON THE ARCHIVE (A, second node B): S `scan`s, `status --node A --second-node B` ARCHIVES Q0 (a line "Included: ... Archived at ..."), the archive directory beside the wallet
     file holds it and the outbox no longer does; `sent` lists it with its record; `receipt` writes `<name>.agcreceipt` beside the wallet file; `check-receipt FILE --node C` exits 0
     (node C is a pruning node, and Q0's block is far below its floor: a receipt for a pruned block is read through it).
 (5) THE SAME ON THE HOME-PRESET PRUNING NODE (P, second node C): T `scan`s and `status`es through P and ARCHIVES Q0b, 1,441 blocks deep, whose block P holds only as a pruned record;
     `sent`, `receipt` and `check-receipt` against P; R `scan`s through P and finds BOTH payments, settled (found N or more blocks below the last block scanned); S's receipt checks against P too.
 (6) A RESTORE and a RESCAN: R is RESTORED from its seed into a fresh file, scans A, and `list`s the same notes (the same settled and arriving counts and totals) as R; `rescan`
     (forget everything, read again) on the restored file leaves the same notes; the restored wallet scanned through P (a node that holds records below its floor) lists them too.
     Then `check-blocks`: R's against A reads every whole block and must find nothing missing; R's against P must stop and say that P is a pruning node.
 (7) A REORGANISATION UNDER THE WALLET (the network is cut 5|5 by banning every cross-half peer, as `list_activation_e2e.py` does): S sends Q through A (first half, X); X mines the
     block holding Q and one more (Q is ONE block deep); the second half (Y) mines MORE blocks and never sees Q; R `scan`s A: finds Q "1 block deep; until it is N blocks deep a
     reorganisation can still undo it" and lists it ARRIVING; S `scan`s and `status`es: Q is "in block h". The cut heals: A moves to Y's heavier chain and Q's block vanishes. R `scan`s:
     "The chain was reorganised: n note(s) found above block f were removed ..." with f below Q's block, and `list` gives back the notes it listed before Q. S `scan`s: "The chain this
     wallet scanned changed ... That record is undone", and S's `status` no longer says Q is in block h. Then 2 more blocks are mined and what both wallets say is RECORDED (not judged:
     the payment may or may not be mined again, and the wallet must say what the chain says).
 (8) The leg ENDS on 16.31's liveness checks (`@ends_on_liveness("wallet-live")`; L2 and L3 skipped by name in `liveness.LEG_SKIPS`) and FAILS if they fail.
 Result: the commit, the machine, the wallet binary's sha256, every step's verbatim output and the files beside each wallet, the verdict by this tool.

Loopback, one operator, LocalNet only: agreement and the wallet's own words, never propagation. `[CANDIDATE]`; nothing here clears I-9. The AGC-16 ten-node cell is ADDRESSED by this file and filled only by a run.
"""
from __future__ import annotations

import sys

sys.dont_write_bytecode = True      # --plan writes nothing, not even a __pycache__

import argparse
import hashlib
import json
import os
import platform
import re
import subprocess
import time
from pathlib import Path

HERE = Path(__file__).resolve().parent
REPO = HERE.parents[1]
sys.path.insert(0, str(HERE))

RESULTS = REPO / "testnet" / "results" / "story-21-28"
RESULT_FILE = "wallet_live.json"
LEG = "wallet-live"
# This driver's own numbers live in dicts (a module-level integer would read as a node constant to test_liveness.Guard).
CFG = {
    "nodes": 10, "archive": 0, "home_node": 1, "receipt_node": 2, "second_node": 3,
    "fund": 4,                    # coinbase blocks that pay S, and the same number that pay T
    "amount_base_units": 10 * 10**9,       # 10 AGC a payment (COIN = 1e9; a harness figure, not a rule)
    "ban_s": 3600, "heal_timeout_s": 300, "dial_after_s": 100,
    "y_blocks": 4,                # blocks the second half mines while cut: more than the first half's two
    "x_blocks_after_q": 1,        # blocks the first half mines AFTER the one holding Q: Q is then one block deep
    "after_heal_blocks": 2, "mine_chunk": 100, "wallet_timeout_s": 900, "status_polls": 6,
    "min_free_mb": 6000, "up_wait_s": 900,
    "passphrase": "wallet-live-passphrase",
}
# What `agc_node --print-constants --network localnet` printed on 2026-12-09, QUOTED so that --plan (which runs no node) can show the arithmetic. The run reads the binary's own
# numbers (agc_live.K) and uses THOSE; the plan's copy is only a preview, and `plan_problems` fails it if it is inconsistent.
ASSUMED = {"MAX_REWIND_DEPTH": 1440, "ROOT_WINDOW_LEN": 200, "BLOCKS_PER_EPOCH": 10, "AGC_COINBASE_MATURITY_LOCALNET": 2}
# Ports and memory, from lib.sh's plan (base B = 28100: monerod p2p B, rpc B+1, zmq B+2; node i: p2p B+100+10i, gRPC +1, HTTP +2): the same plan as every ten-node leg, so never beside one.
CFG["base_port"] = 28100
PORTS = [CFG["base_port"] + d for d in (0, 1, 2)] + [CFG["base_port"] + 100 + 10 * i + d for i in range(CFG["nodes"]) for d in (0, 1, 2)]
CFG["memory_mb"] = 5200       # ten agc_node (about 420 MB each) and a regtest monerod (about 700 MB): up.sh's own figure
PROCESSES = "monerod regtest and 10 agc_node processes (node 0 an archive, nodes 1..9 prune proofs; tmux session agc-testnet, testnet/run/), the release agc-wallet, the pinned agc_prover"
COMMAND = "python3 testnet/scripts/wallet_live.py"
UP_PRUNE = "1,2,3,4,5,6,7,8,9"
FOREIGN_NOTE = ("ports 28100..28292 are the plan of `testnet/scripts/lib.sh` and of every ten-node leg and of 20.23's `eclipse` family: never run beside any of them "
                "(`free -m` must show at least min_free_mb available; two loops use the machine in the same hours)")
SCOPE = "Loopback, one operator, LocalNet only: agreement and the wallet's own words, never propagation. [CANDIDATE]; nothing clears I-9."
ACK = "I understand that losing my seed means losing my coins permanently"


# ---------------------------------------------------------------------------------------------------------------------------------------------
# pure: the schedule and the plan
# ---------------------------------------------------------------------------------------------------------------------------------------------
def schedule(consts: dict | None = None) -> dict:
    """PURE. Every height the leg acts at, from the node's own constants (`consts`: MAX_REWIND_DEPTH, ROOT_WINDOW_LEN, BLOCKS_PER_EPOCH, AGC_COINBASE_MATURITY_LOCALNET).
    The cap is QUOTED (`docs/mechanisms.md` section 2: it is defined there and nowhere else): a pruning node's floor is the tip minus the cap once the chain is ROOT_WINDOW_LEN + cap
    long (Story 1.25; `agc_live.RETENTION`). The leg ends its long mine at TIP = that length + 1, so the floor is 1 and ... the home-preset payment's block `hb` = TIP - cap - 1 is the
    LAST block below the floor (a pruned record), and it is cap + 1 blocks below the tip: 1,441 deep at the cap of 1,440."""
    c = ASSUMED if consts is None else consts
    rewind, root, epoch, maturity = c["MAX_REWIND_DEPTH"], c["ROOT_WINDOW_LEN"], c["BLOCKS_PER_EPOCH"], c["AGC_COINBASE_MATURITY_LOCALNET"]
    fund = 2 * CFG["fund"]                 # S's blocks, then T's
    retention = root + rewind
    tip = retention + 1
    floor = tip - rewind
    hb = tip - rewind - 1
    spend_at = max(fund + maturity, (fund // epoch + 1) * epoch - 1)      # `agc_live.filler_target`: the tip at which S can pay with `owed` > 0
    h0 = spend_at + 1                                                    # Q0's block (mined as the next block)
    return {"rewind_cap": rewind, "retention": retention, "tip": tip, "floor": floor, "fund_blocks": fund, "spend_at": spend_at, "q0_block": h0, "q0b_send_at": hb - 1,
            "q0b_block": hb, "q0b_depth": tip - hb, "blocks_mined_for_depth": tip, "reorg_fork_tip": tip, "reorg_q_block": tip + 1, "x_tip": tip + 1 + CFG["x_blocks_after_q"],
            "y_tip": tip + CFG["y_blocks"], "chunks": -(-(tip - hb) // CFG["mine_chunk"])}


def steps_text(s: dict) -> list[str]:
    a, p, b, c = CFG["archive"], CFG["home_node"], CFG["second_node"], CFG["receipt_node"]
    return [
        f"down.sh; up.sh --nodes {CFG['nodes']} --monero regtest --prune {UP_PRUNE} --build (node {a} an archive, nodes 1..9 pruning); the wallet release build and its sha256; the pinned prover",
        f"(1) create S, T and R; mine {s['fund_blocks']} blocks paying S then T; mine to {s['spend_at']}; S and T scan -> list: every funded note ARRIVING, none settled, the class line says {s['rewind_cap']}",
        f"(2) S send Q0 to R through node {a} (--details-stdin): accepted, pending; status --node {a} --second-node {b} (pending, the two nodes agree); mine 1 (block {s['q0_block']}); S scan, status (in block {s['q0_block']}); R scan finds it",
        f"(3) mine to {s['q0b_send_at']}; T send Q0b through the pruning node {p}; mine 1 (block {s['q0b_block']}); mine to {s['tip']} in chunks of {CFG['mine_chunk']} ({s['chunks']} chunks), one tip each; "
        f"Q0b is then {s['q0b_depth']} blocks deep (the cap + 1) and its block is a pruned record on nodes 1..9",
        f"(4) on the archive: S scan; status --node {a} --second-node {b} ARCHIVES Q0; sent; receipt; check-receipt --node {c}",
        f"(5) on the pruning node: T scan --node {p}; status --node {p} --second-node {c} ARCHIVES Q0b; sent, receipt, check-receipt --node {p}; R scan --node {p} finds both, settled; S's receipt against {p}",
        f"(6) restore R from its seed into a fresh file, scan {a}, list = R's list; rescan, list = R's list; scan through {p}, list = R's list; R check-blocks --node {a} finds nothing missing, --node {p} is refused as pruned",
        f"(7) cut 5|5; S send Q through node {a}; first half mines block {s['reorg_q_block']} (Q) and {CFG['x_blocks_after_q']} more; second half mines {CFG['y_blocks']} (tip {s['y_tip']}); R scan/list, S scan/status "
        f"(Q is 1 block deep); heal; R scan (reorganised, f below {s['reorg_q_block']}), list = before; S scan (record undone), status; mine {CFG['after_heal_blocks']}; both wallets' words recorded",
        "end on the six liveness checks (L2, L3 skipped by name); down.sh",
    ]


PASS_CONDITIONS = [
    "(1) all three wallets print an address and a seed of at least 12 words, the wallet file exists; S's and T's lists name the cap N = MAX_REWIND_DEPTH in their class lines, with `fund` notes arriving and 0 settled",
    "(2) the send prints `answer: accepted. It holds the payment, pending a block` and a payment length from the node's printed shapes; the status before the block says nothing about a block holding the payment "
    "and the two nodes agree on hash and note root; after it, S's status says `this payment is in block h0` and is not archived; R's scan finds a payment in block h0",
    "(3) Q0b is accepted by the pruning node; the chain reaches the tip of the schedule with one tip at every chunk; the pruning nodes hold a record, not a whole block, at hb",
    "(4) S's status prints `Included:` ... `Archived at` for Q0; the archive directory holds a file and the outbox none; sent names Q0; receipt writes the file; check-receipt against node C exits 0",
    "(5) the same for Q0b by T through the pruning node (T's status prints `Included:` ... `Archived at`, its archive holds a file); R's list (after a scan through the pruning node) has settled_notes = 2 and arriving as before",
    "(6) the restored wallet's address equals R's, its list has R's settled and arriving counts and totals, before and after rescan, on A and on P; check-blocks against A exits 0 over blocks 1 to the tip with both of R's payments among them, and against P it exits non-zero and names the pruning node",
    "(7) R finds Q `1 block deep`, arriving; after the heal R's scan prints `The chain was reorganised: n note(s) found above block f were removed` with n >= 1 and f < Q's block and R's list has R's earlier counts; "
    "S's scan prints `The chain this wallet scanned changed` and `That record is undone`; S's status no longer says `this payment is in block h`; the two halves differ above the fork while cut",
]


def plan() -> dict:
    s = schedule()
    return {"leg": LEG, "story": "21.28", "schedule": s, "processes": PROCESSES, "ports": PORTS, "memory_mb": CFG["memory_mb"], "command": COMMAND,
            "up_flags": f"--nodes {CFG['nodes']} --monero regtest --prune {UP_PRUNE}", "results_dir": "testnet/results/story-21-28/", "result": RESULT_FILE,
            "steps": steps_text(s), "pass_conditions": PASS_CONDITIONS,
            "pass_condition": "every step's judge passes: " + " | ".join(PASS_CONDITIONS), "assumed_constants": ASSUMED,
            "scope": SCOPE}


def plan_problems(p: dict) -> list[str]:
    """PURE. What is wrong with the plan: the depth must be the cap + 1 and the payment's block the last block below the floor, the funding and the first payment must come before the
    long mine, the partition's halves must differ (Y mines more than X), the nodes must be distinct and inside the network, and every field a reader needs must be stated."""
    bad = []
    s = p["schedule"]
    if s["q0b_depth"] != s["rewind_cap"] + 1:
        bad.append(f"the home-preset payment is {s['q0b_depth']} blocks deep, the story asks for the cap + 1 ({s['rewind_cap'] + 1})")
    if not s["q0b_block"] < s["floor"]:
        bad.append("the home-preset payment's block is not below the pruning floor: no node would hold it as a pruned record")
    if s["q0b_block"] != s["floor"] - 1:
        bad.append("the home-preset payment's block must be the LAST block below the floor")
    if s["tip"] != s["retention"] + 1:
        bad.append("the long mine must end one block past the retention length (the first tip with a floor above 0)")
    if not s["spend_at"] < s["q0_block"] < s["q0b_send_at"] < s["q0b_block"] < s["tip"]:
        bad.append("the schedule's heights are not in order: funding, Q0, Q0b, the long mine")
    if s["q0b_send_at"] - s["q0_block"] < 3:
        bad.append("Q0b follows Q0 too closely: the wallet's own change must be able to arrive first")
    if not s["y_tip"] > s["x_tip"]:
        bad.append("the second half must be the heavier side (the first half's chain must lose and Q's block vanish)")
    if CFG["x_blocks_after_q"] < 1:
        bad.append("Q must be one block deep in the first half before the cut heals")
    if s["reorg_q_block"] != s["tip"] + 1:
        bad.append("Q's block must be the first above the fork")
    nodes = [CFG["archive"], CFG["home_node"], CFG["receipt_node"], CFG["second_node"]]
    if len(set(nodes)) != len(nodes) or not all(0 <= n < CFG["nodes"] for n in nodes):
        bad.append("the archive, home-preset, receipt and second nodes must be four different nodes of the network")
    if CFG["archive"] != 0:
        bad.append("node 0 is the archive (up.sh --prune 1..9 names the rest)")
    if CFG["nodes"] != 10 or CFG["nodes"] // 2 * 2 != CFG["nodes"]:
        bad.append("the leg is a TEN-node leg, split five and five")
    if len(PORTS) != len(set(PORTS)):
        bad.append("a port is used twice")
    for k in ("processes", "ports", "memory_mb", "command", "steps", "pass_condition", "pass_conditions", "result", "up_flags", "scope"):
        if not p.get(k):
            bad.append(f"no {k}")
    if p["memory_mb"] > 8000:
        bad.append(f"{p['memory_mb']} MB is more than the machine can give while the other loop runs")
    if len(p.get("steps", [])) < 9:
        bad.append("the plan names fewer steps than the story's acceptance criteria")
    return bad


def print_plan(p: dict, as_json: bool) -> None:
    if as_json:
        print(json.dumps({"plan": p, "cfg": CFG, "note": FOREIGN_NOTE}, indent=1))
        return
    s = p["schedule"]
    print(f"{p['leg']}: {p['processes']}\n  ports {p['ports'][0]}..{p['ports'][-1]} ({len(p['ports'])})  memory ~{p['memory_mb']} MB\n  up.sh {p['up_flags']}")
    print(f"  heights (with the cap {s['rewind_cap']}, quoted): fund 1..{s['fund_blocks']}, spend from {s['spend_at']}, Q0 in block {s['q0_block']}, Q0b sent at tip {s['q0b_send_at']} and in block {s['q0b_block']}, "
          f"long mine to {s['tip']} (floor {s['floor']}; Q0b {s['q0b_depth']} deep); cut at {s['reorg_fork_tip']}: first half to {s['x_tip']}, second to {s['y_tip']}")
    for k, st in enumerate(p["steps"], 1):
        print(f"  step {k}: {st}")
    for pc in p["pass_conditions"]:
        print(f"  pass {pc}")
    print(f"  command: {p['command']}\n  result: {p['results_dir']}{p['result']}\n  {FOREIGN_NOTE}\n  {p['scope']}")


# ---------------------------------------------------------------------------------------------------------------------------------------------
# pure: reading the wallet's own words
# ---------------------------------------------------------------------------------------------------------------------------------------------
NUM = r"[\d,]+"
RE_ADDRESS = re.compile(r"Your address: (\S+)")
RE_SEED = re.compile(r"^\s*\d+\. (\S+)$", re.M)
RE_SETTLED = re.compile(rf"Settled \(found ({NUM}) or more blocks below the last block scanned\): (.+?) in ({NUM}) note\(s\)\.")
RE_ARRIVING = re.compile(rf"Arriving \(found fewer than ({NUM}) blocks below it; .*?\): (.+?) in ({NUM}) note\(s\)\.", re.S)
RE_FOUND = re.compile(r"Found a payment of (.+?) in block (\d+)(?:, (.+?))?\.(?:\s|$)")
RE_WIRE = re.compile(r"in a payment of (\d+) bytes")
RE_ACCEPTED = re.compile(r"answer: accepted\. It holds the payment, pending a block")
RE_IN_BLOCK = re.compile(r"this payment is in block (\d+)")
RE_REORG = re.compile(r"The chain was reorganised: (\d+) note\(s\) found above block (\d+) were removed")
RE_AGREE = re.compile(r"agree on the block hash and the note root of all (\d+) blocks they both served, up to block (\d+)")
RE_ARCHIVED_LINE = re.compile(r"^\s*Included: .*Archived at (\S+)", re.M)


def to_int(text: str) -> int:
    return int(text.replace(",", ""))


def parse_classes(list_out: str) -> dict | None:
    """PURE. The two class lines of `list`: {settled_depth, settled_amount, settled_notes, arriving_depth, arriving_amount, arriving_notes}, or None when either is missing."""
    s, a = RE_SETTLED.search(list_out), RE_ARRIVING.search(list_out)
    if not s or not a:
        return None
    return {"settled_depth": to_int(s.group(1)), "settled_amount": s.group(2), "settled_notes": to_int(s.group(3)),
            "arriving_depth": to_int(a.group(1)), "arriving_amount": a.group(2), "arriving_notes": to_int(a.group(3))}


def parse_found(scan_out: str) -> list[dict]:
    """PURE. Every `Found a payment of A in block H[, depth words].` of a scan."""
    return [{"amount": m.group(1), "height": int(m.group(2)), "depth": m.group(3) or ""} for m in RE_FOUND.finditer(scan_out)]


def parse_created(out: str) -> dict:
    return {"address": (RE_ADDRESS.search(out) or [None, None])[1], "words": RE_SEED.findall(out)}


def _v(why: list[str]) -> tuple[str, list[str]]:
    return ("pass" if not why else "fail"), why


def judge_created(out: str, name: str, file_exists: bool) -> tuple[str, list[str]]:
    """PURE. `create` printed an address and the seed (at least 12 words; a real one is 24), and the wallet file is where it said."""
    c = parse_created(out)
    why = []
    if not c["address"]:
        why.append(f"{name}: no `Your address:` line")
    if len(c["words"]) < 12:
        why.append(f"{name}: the seed shown has {len(c['words'])} words")
    if not file_exists:
        why.append(f"{name}: the wallet file is not on disk")
    return _v(why)


def judge_classes(list_out: str, rewind: int, settled: int | None = None, arriving: int | None = None, who: str = "") -> tuple[str, list[str]]:
    """PURE. `list`'s own class lines name the chain's cap, and hold the counts asked for (None: not judged)."""
    c = parse_classes(list_out)
    if c is None:
        return "fail", [f"{who}list printed no Settled and Arriving class lines"]
    why = []
    if c["settled_depth"] != rewind or c["arriving_depth"] != rewind:
        why.append(f"{who}the wallet's class lines say {c['settled_depth']}/{c['arriving_depth']} blocks, the chain's cap is {rewind}")
    if settled is not None and c["settled_notes"] != settled:
        why.append(f"{who}settled notes {c['settled_notes']}, wanted {settled}")
    if arriving is not None and c["arriving_notes"] != arriving:
        why.append(f"{who}arriving notes {c['arriving_notes']}, wanted {arriving}")
    return _v(why)


def judge_same_notes(a: str, b: str, who: str) -> tuple[str, list[str]]:
    """PURE. Two lists show the same notes: the same counts and totals in both classes (the listing's own tip line may differ, it names a node)."""
    ca, cb = parse_classes(a), parse_classes(b)
    if ca is None or cb is None:
        return "fail", [f"{who}: a list printed no class lines"]
    keys = ("settled_amount", "settled_notes", "arriving_amount", "arriving_notes")
    why = [f"{who}: {k} differs: {ca[k]} vs {cb[k]}" for k in keys if ca[k] != cb[k]]
    return _v(why)


def judge_accepted(out: str, wire_lengths: tuple[int, ...], who: str) -> tuple[str, list[str]]:
    """PURE. The send's own words: accepted and pending, and a payment length that is one of the shapes the node prints."""
    why = []
    if not RE_ACCEPTED.search(out):
        why.append(f"{who}: the node's answer `accepted. It holds the payment, pending a block` is not in the output")
    m = RE_WIRE.search(out)
    if not m:
        why.append(f"{who}: the wallet did not say how large the payment was")
    elif int(m.group(1)) not in wire_lengths:
        why.append(f"{who}: the payment is {m.group(1)} bytes, the node's shapes are {sorted(wire_lengths)}")
    return _v(why)


def judge_status_pending(out: str, who: str) -> tuple[str, list[str]]:
    """PURE. Before a block holds the payment, `status` names no block as holding it and does not archive it."""
    why = []
    if RE_IN_BLOCK.search(out):
        why.append(f"{who}: status says a block holds the payment before one was mined")
    if RE_ARCHIVED_LINE.search(out):
        why.append(f"{who}: status archived a payment no block holds")
    return _v(why)


def judge_two_nodes_agree(out: str, who: str) -> tuple[str, list[str]]:
    """PURE. The comparison line of the second node: `agree on the block hash and the note root of all N blocks ...`, N > 0, and no `not compared` / `Nothing was compared`."""
    why = []
    m = RE_AGREE.search(out)
    if not m:
        why.append(f"{who}: no line saying the two nodes agree on hash and note root")
    elif int(m.group(1)) == 0:
        why.append(f"{who}: the two nodes agreed on 0 blocks")
    if "was not compared with your node" in out or "Nothing was compared" in out:
        why.append(f"{who}: the wallet says the second node was not compared")
    return _v(why)


def judge_included_not_archived(out: str, height: int, who: str) -> tuple[str, list[str]]:
    """PURE. After the wallet's own scan recorded the payment: `this payment is in block h` and not archived (it waits for depth)."""
    why = []
    heights = {int(x) for x in RE_IN_BLOCK.findall(out)}
    if height not in heights:
        why.append(f"{who}: status does not say `this payment is in block {height}` (it says {sorted(heights)})")
    if RE_ARCHIVED_LINE.search(out):
        why.append(f"{who}: status archived the payment before it was deep enough")
    return _v(why)


def judge_archived(out: str, height: int, how_many: int, who: str) -> tuple[str, list[str]]:
    """PURE. At depth, `status` prints `Included: ... Archived at ...` for at least `how_many` payments, one of them in block `height`."""
    lines = RE_ARCHIVED_LINE.findall(out)
    why = []
    if len(lines) < how_many:
        why.append(f"{who}: {len(lines)} archived line(s), wanted at least {how_many}")
    if not any(RE_ARCHIVED_LINE.match(ln) and re.search(rf"in block {height}\b", ln) for ln in out.splitlines()):
        why.append(f"{who}: no archived line names block {height}")
    return _v(why)


def judge_found(scan_out: str, height: int, who: str, depth_words: str | None = None) -> tuple[str, list[str]]:
    """PURE. The scan found a payment in block `height` (and, when asked, with these depth words)."""
    f = [x for x in parse_found(scan_out) if x["height"] == height]
    if not f:
        return "fail", [f"{who}: no `Found a payment ... in block {height}` in the scan: {[x['height'] for x in parse_found(scan_out)]}"]
    if depth_words is not None and depth_words not in f[0]["depth"]:
        return "fail", [f"{who}: the payment is described `{f[0]['depth']}`, expected it to say `{depth_words}`"]
    return "pass", []


def judge_files(listing: dict[str, list[str]], archived_at_least: int, outbox_excludes: list[str], who: str) -> tuple[str, list[str]]:
    """PURE. `listing` = {"archive": [file names], "outbox": [file names]} read from disk beside the wallet file: the archive holds at least that many files, and the outbox none of `outbox_excludes`."""
    why = []
    if len(listing.get("archive", [])) < archived_at_least:
        why.append(f"{who}: the archive holds {len(listing.get('archive', []))} file(s), wanted at least {archived_at_least}")
    still = [n for n in outbox_excludes if n in listing.get("outbox", [])]
    if still:
        why.append(f"{who}: the outbox still holds {still}")
    return _v(why)


def judge_rc(res: dict, who: str) -> tuple[str, list[str]]:
    return _v([] if res.get("rc") == 0 else [f"{who}: exit code {res.get('rc')}: {(res.get('stderr') or res.get('stdout') or '')[-200:]}"])


def judge_blocks_checked(res: dict, tip: int, payments: int) -> tuple[str, list[str]]:
    """PURE. `check-blocks` on a node that keeps every block: it ended well, over every block the wallet scanned, and tried at least the payments the leg made."""
    why = list(judge_rc(res, "check-blocks on the archive")[1])
    m = re.search(r"Checked blocks (\d+) to (\d+) as .* tried its keys on all (\d+) payment", res.get("stdout") or "", re.S)
    if not m:
        why.append("check-blocks on the archive did not say what it checked")
    else:
        first, last, tried = (int(x) for x in m.groups())
        if (first, last) != (1, tip):
            why.append(f"check-blocks read blocks {first} to {last}, wanted 1 to {tip}")
        if tried < payments:
            why.append(f"check-blocks tried {tried} payment(s), the chain holds at least {payments}")
    return _v(why)


def judge_blocks_refused_as_pruned(res: dict) -> tuple[str, list[str]]:
    """PURE. `check-blocks` on a pruning node must never pass: it stops and names the reason."""
    why = []
    if res.get("rc") in (0, -1):
        why.append(f"check-blocks on the pruning node exited {res.get('rc')}, wanted a refusal")
    if "is a pruning node and holds no whole block below" not in (res.get("stderr") or "") + (res.get("stdout") or ""):
        why.append("check-blocks on the pruning node did not name the reason")
    return _v(why)


def judge_reorg_received(scan_out: str, list_before: str, list_after: str, q_block: int, who: str = "R") -> tuple[str, list[str]]:
    """PURE. After the heal, the RECEIVING wallet's scan says the chain was reorganised, with notes removed from above a block BELOW Q's, and its list gives back the notes it had before Q."""
    why = []
    m = RE_REORG.search(scan_out)
    if not m:
        why.append(f"{who}: the scan does not say `The chain was reorganised: n note(s) found above block f were removed`")
    else:
        if int(m.group(1)) < 1:
            why.append(f"{who}: the reorganisation removed {m.group(1)} notes, Q's note should have gone")
        if not int(m.group(2)) < q_block:
            why.append(f"{who}: the rollback is to block {m.group(2)}, not below Q's block {q_block}")
    if any(x["height"] == q_block for x in parse_found(scan_out)):
        why.append(f"{who}: the scan found a payment in block {q_block} again (that block is not on the chain any more)")
    why += judge_same_notes(list_before, list_after, f"{who}'s list after the reorganisation against before Q")[1]
    return _v(why)


def judge_reorg_sent(scan_out: str, status_out: str, q_block: int, who: str = "S") -> tuple[str, list[str]]:
    """PURE. After the heal, the SENDING wallet's scan says its record changed and is undone, and its status no longer says Q is in the block that vanished."""
    why = []
    if "The chain this wallet scanned changed" not in scan_out:
        why.append(f"{who}: the scan does not say `The chain this wallet scanned changed`")
    if "That record is undone" not in scan_out:
        why.append(f"{who}: the scan does not say `That record is undone`")
    if q_block in {int(x) for x in RE_IN_BLOCK.findall(status_out)}:
        why.append(f"{who}: status still says `this payment is in block {q_block}`, a block the chain no longer has")
    if any(RE_ARCHIVED_LINE.match(ln) and re.search(rf"in block {q_block}\b", ln) for ln in status_out.splitlines()):
        why.append(f"{who}: status archived Q at the vanished block {q_block}")
    return _v(why)


def judge_halves_differ(hash_x: str | None, hash_y: str | None, x_tip: int, y_tip: int, s: dict) -> tuple[str, list[str]]:
    """PURE. While cut, the two halves hold different blocks at the first height above the fork, at the schedule's tips."""
    why = []
    if not hash_x or not hash_y or hash_x == hash_y:
        why.append(f"the halves did not diverge at height {s['reorg_q_block']}: {str(hash_x)[:10]} vs {str(hash_y)[:10]}")
    if (x_tip, y_tip) != (s["x_tip"], s["y_tip"]):
        why.append(f"the halves are at {x_tip} and {y_tip}, the schedule says {s['x_tip']} and {s['y_tip']}")
    return _v(why)


def verdict(parts: dict[str, tuple[str, list[str]]]) -> tuple[str, list[str]]:
    """PURE. The leg's verdict from its judged parts: pass only when every part passed AND every part of the schedule was judged."""
    need = {"1_create_fund_scan", "2_send_status_second_node", "3_home_node_send_deep_mine", "4_archive_at_depth", "5_home_node_at_depth", "6_restore_rescan", "7_reorganisation"}
    why = [f"part {k} was not judged" for k in sorted(need - set(parts))]
    for k, (v, w) in parts.items():
        if v != "pass":
            why += [f"{k}: {x}" for x in w] or [f"{k}: {v}"]
    return ("pass" if not why else "fail"), why


# ---------------------------------------------------------------------------------------------------------------------------------------------
# the leg. `L` is the agc_live module, passed in by cmd_wallet_live so this file imports none of it (importing it runs `agc_node --print-constants`).
# ---------------------------------------------------------------------------------------------------------------------------------------------
def sha256_file(p: Path) -> str:
    h = hashlib.sha256()
    with p.open("rb") as f:
        for chunk in iter(lambda: f.read(1 << 20), b""):
            h.update(chunk)
    return h.hexdigest()


def wallet_exe() -> Path:
    return REPO / "wallet" / "target" / "release" / "agc-wallet"


def plonk_dir() -> Path:
    return REPO / "wallet" / "target" / "plonk-assets"


def listing_of(wdir: Path, name: str) -> dict[str, list[str]]:
    """The files beside wallet `name`: the wallet file, `outbox/` and `archive/` (the wallet's own places: `route::outbox_dir`, `route::archive_dir`)."""
    out: dict[str, list[str]] = {}
    for d in ("outbox", "archive"):
        p = wdir / name / d
        out[d] = sorted(x.name for x in p.rglob("*") if x.is_file()) if p.is_dir() else []
    out["wallet_file"] = [f"{name}.agcw"] if (wdir / name / f"{name}.agcw").is_file() else []
    return out


class Wallets:
    """Runs the REAL `agc-wallet` and keeps every command, its stdout and stderr, its exit code and the files beside the wallet, in order."""

    def __init__(self, L, net, wdir: Path, log: list):
        self.L, self.net, self.wdir, self.log = L, net, wdir, log

    def wfile(self, name: str) -> Path:
        (self.wdir / name).mkdir(exist_ok=True)      # a folder of its own: another wallet's outbox beside it stops a scan
        return self.wdir / name / f"{name}.agcw"

    def run(self, step: str, name: str, *args: str, stdin: str = "", node: int | None = None, second: int | None = None, passphrase: bool = True) -> dict:
        exe = wallet_exe()
        cmd = [str(exe), "--wallet", str(self.wfile(name)), "--passphrase-stdin", *args, "--network", "local"]
        if node is not None:
            cmd += ["--node", self.L.grpc_of(self.net, node), "--allow-plaintext"]
        if second is not None:
            cmd += ["--second-node", self.L.grpc_of(self.net, second)]
        env = {**os.environ, "AGC_PLONK_DIR": str(plonk_dir())}
        t0 = time.monotonic()
        try:
            r = subprocess.run(cmd, input=((CFG["passphrase"] + "\n") if passphrase else "") + stdin, capture_output=True, text=True, timeout=CFG["wallet_timeout_s"], env=env)
            rc, out, err = r.returncode, r.stdout, r.stderr
        except subprocess.TimeoutExpired as e:
            rc, out, err = -1, (e.stdout or b"").decode(errors="replace") if isinstance(e.stdout, bytes) else (e.stdout or ""), f"timed out after {CFG['wallet_timeout_s']} s"
        rec = {"step": step, "wallet": name, "argv": [a for a in cmd[1:]], "rc": rc, "stdout": out, "stderr": err, "seconds": round(time.monotonic() - t0, 1), "files": listing_of(self.wdir, name)}
        self.log.append(rec)
        return rec

    def must(self, step: str, name: str, *args: str, **kw) -> dict:
        r = self.run(step, name, *args, **kw)
        if r["rc"] != 0:
            raise self.L.Fail(f"agc-wallet {args[0] if args else ''} on {name} ({step}) exited {r['rc']}: {(r['stderr'] or r['stdout']).strip()[-400:]}")
        return r


def say(L, msg: str) -> None:
    L.say(f"[wallet-live] {msg}")


def run(a, net, res: dict, L) -> None:
    """The leg. A Fail (from the agc_live module) is a red; the liveness checks run after it returns (the decorator)."""
    A, Fail, K = L.A, L.Fail, L.K
    t_start = time.monotonic()
    if net.n != CFG["nodes"]:
        raise Fail(f"wallet-live is a TEN-node leg; this network has {net.n} nodes")
    consts = {k: K[k] for k in ASSUMED if k in K}
    if set(consts) != set(ASSUMED):
        raise Fail(f"`agc_node --print-constants` lacks {sorted(set(ASSUMED) - set(consts))}: the schedule is derived from the node's numbers")
    s = schedule(consts)
    bad = plan_problems({**plan(), "schedule": s})
    if bad:
        raise Fail("the schedule for the node's constants is not sound: " + "; ".join(bad))
    arch, home, rcpt, second = CFG["archive"], CFG["home_node"], CFG["receipt_node"], CFG["second_node"]
    for i in range(net.n):       # the network must be the one this leg needs (as cmd_prune checks)
        text = (Path(net.nodes[i]["dir"]) / "start.sh").read_text()
        if ("--prune-proofs" in text) != (i != arch):
            raise Fail(f"node {i}'s start.sh {'lacks' if i != arch else 'carries'} --prune-proofs: start the network with `up.sh --prune {UP_PRUNE}` (wallet_live.py does)")
    exe = wallet_exe()
    if not exe.exists():
        raise Fail(f"{exe} is missing: build it (cd wallet && cargo build --release)")
    if not L.PAY.exists():      # said now, not after the 20 minutes of the leg
        raise Fail(f"{L.PAY} is missing: the liveness checks after the leg pay with it (cd node && cargo build --release -p agc_node --bins --example agc_pay --features localnet-foundation-signer)")
    if not (plonk_dir() / "agc_prover").exists():
        raise Fail(f"{plonk_dir()}/agc_prover is missing: the wallet refuses an unpinned prover (circuits/plonk/cmd/agc_prover/install.sh)")
    first_lens = (L.WIRE_ONE_INPUT_FIRST, L.WIRE_TWO_INPUT_FIRST)
    any_lens = L.WIRE_ONE_INPUTS + L.WIRE_TWO_INPUTS
    tip = L.require_single_tip(net, "start", timeout=60)
    if tip["height"] != 0:
        raise Fail(f"wallet-live needs a FRESH network at height 0, not {tip['height']}")
    L.require_healthy(net)
    first, secondh = net.half("a"), net.half("b")
    miners_a, miners_b = net.miners_in(first), net.miners_in(secondh)
    if not miners_a or not miners_b or arch not in first:
        raise Fail(f"each half needs a miner and node {arch} must be in the first: halves {first} | {secondh}, miners {net.miners}")
    wdir = A.RUN / "wallets" / f"story-21-28-{time.strftime('%Y%m%dT%H%M%S')}"
    wdir.mkdir(parents=True)
    log: list = []
    W = Wallets(L, net, wdir, log)
    parts: dict = {}
    res.update({"schedule": s, "constants": consts, "wallet": {"path": str(exe), "sha256": sha256_file(exe), "prover_dir": str(plonk_dir()),
                "prover_sha256": sha256_file(plonk_dir() / "agc_prover")}, "nodes": {"archive": arch, "home_preset_pruning": home, "receipt": rcpt, "second": second},
                "wallet_dir": str(wdir), "times": {}, "commands": log, "parts": {}, "scope": SCOPE})

    def keep(name: str, v: tuple[str, list[str]], extra: dict | None = None) -> None:
        parts[name] = v
        res["parts"][name] = {"verdict": v[0], "reasons": v[1], **(extra or {})}
        say(L, f"{name}: {v[0].upper()}" + (f" ({'; '.join(v[1][:2])})" if v[1] else ""))

    def merge(*vs: tuple[str, list[str]]) -> tuple[str, list[str]]:
        why = [x for v in vs for x in v[1]]
        return _v(why)

    def timed(n: str) -> None:
        res["times"][n] = round(time.monotonic() - t_start, 1)

    def mined(node: int, n: int, what: str) -> dict:
        rows = L.mine(net, node, n)
        if len(rows) != n:
            raise Fail(f"{what}: agc_miner printed {len(rows)} of {n} blocks")
        L.require_single_tip(net, what, timeout=a.settle, want=rows[-1]["hash"])
        return rows[-1]

    def mine_to(node: int, target: int, what: str) -> dict:
        cur = L.agc_tip(net, node)["height"]
        if cur > target:
            raise Fail(f"{what}: the tip {cur} is already above the target {target}")
        last = None
        while cur < target:
            n = min(CFG["mine_chunk"], target - cur)
            last = mined(node, n, f"{what} (at {cur})")
            cur = last["height"]
        return last or L.require_single_tip(net, what, timeout=a.settle)

    amount = str(CFG["amount_base_units"])
    details = lambda to: f"to {to}\namount {amount}\ncity {L.CITY}\n\n"      # noqa: E731
    say(L, f"{net.n} nodes; archive {arch}, home-preset pruning node {home}, second {second}, receipt {rcpt}; cap {s['rewind_cap']}; tip to reach {s['tip']}; Q0b in block {s['q0b_block']} ({s['q0b_depth']} deep)")

    # ---- (1) create, fund, scan, list
    def create(name: str) -> dict:
        # `create` reads the passphrase twice (new_passphrase), then the backup challenge: the acknowledgement skips it. W.run prepends the first passphrase line.
        r = W.must("1 create", name, "create", stdin=f"{CFG['passphrase']}\n{ACK}\n")
        return {**parse_created(r["stdout"]), "result": r}
    cs, ct, cr = create("S"), create("T"), create("R")
    created = merge(*(judge_created(c["result"]["stdout"], n, W.wfile(n).is_file()) for n, c in (("S", cs), ("T", ct), ("R", cr))))
    fund_s = L.mine(net, arch, CFG["fund"], coinbase=(L.pair_address_pk(cs["address"]), "44" * 32))
    fund_t = L.mine(net, arch, CFG["fund"], coinbase=(L.pair_address_pk(ct["address"]), "55" * 32))
    if len(fund_s) != CFG["fund"] or len(fund_t) != CFG["fund"]:
        raise Fail(f"funding: {len(fund_s)} and {len(fund_t)} of {CFG['fund']} blocks")
    L.require_single_tip(net, "after funding", timeout=a.settle, want=fund_t[-1]["hash"])
    if s["spend_at"] > fund_t[-1]["height"]:
        mined(arch, s["spend_at"] - fund_t[-1]["height"], "to the first spendable height")
    W.must("1 scan S", "S", "scan", node=arch)
    W.must("1 scan T", "T", "scan", node=arch)
    ls = W.must("1 list S", "S", "list")
    lt = W.must("1 list T", "T", "list")
    keep("1_create_fund_scan", merge(created, judge_classes(ls["stdout"], s["rewind_cap"], settled=0, arriving=CFG["fund"], who="S: "),
                                     judge_classes(lt["stdout"], s["rewind_cap"], settled=0, arriving=CFG["fund"], who="T: ")),
         {"S_classes": parse_classes(ls["stdout"]), "T_classes": parse_classes(lt["stdout"])})
    timed("1")

    # ---- (2) send Q0 through the archive, status with a second node, mine, scan, status
    sd = W.must("2 send Q0", "S", "send", "--details-stdin", stdin=details(cr["address"]), node=arch)
    st0 = W.must("2 status before the block", "S", "status", node=arch, second=second)
    mined_q0 = mined(arch, 1, "Q0's block")
    h0 = mined_q0["height"]
    W.must("2 scan S", "S", "scan", node=arch)
    st1 = W.must("2 status after the block", "S", "status", node=arch, second=second)
    rs = W.must("2 scan R", "R", "scan", node=arch)
    keep("2_send_status_second_node", merge(judge_accepted(sd["stdout"], first_lens, "Q0 send (a first payment to R)"), judge_status_pending(st0["stdout"], "status before the block"),
                                            judge_two_nodes_agree(st0["stdout"], "status before the block"), judge_included_not_archived(st1["stdout"], h0, "status after the block"),
                                            judge_found(rs["stdout"], h0, "R's scan"), _v([] if h0 == s["q0_block"] else [f"Q0 is in block {h0}, the schedule says {s['q0_block']}"])),
         {"q0_block": h0, "q0_wire_bytes": (RE_WIRE.search(sd["stdout"]) or [0, None])[1]})
    timed("2")

    # ---- (3) Q0b by T through the home-preset pruning node, timed to be cap + 1 below the tip the leg ends on, then the long mine
    mine_to(arch, s["q0b_send_at"], "to Q0b's send height")
    sdb = W.must("3 send Q0b via the pruning node", "T", "send", "--details-stdin", stdin=details(cr["address"]), node=home)
    qb = mined(home, 1, "Q0b's block")
    hb = qb["height"]
    t_mine = time.monotonic()
    top = mine_to(arch, s["tip"], "the long mine")
    res["long_mine"] = {"from": hb, "to": top["height"], "seconds": round(time.monotonic() - t_mine, 1), "blocks_a_second": round((top["height"] - hb) / max(time.monotonic() - t_mine, 1e-9), 2)}
    L.require_healthy(net)
    why3 = []
    if hb != s["q0b_block"]:
        why3.append(f"Q0b is in block {hb}, the schedule says {s['q0b_block']}")
    if top["height"] != s["tip"]:
        why3.append(f"the long mine ended at {top['height']}, the schedule says {s['tip']}")
    listings = {i: L.require_listing(net, i, top["height"], i == arch, "after the long mine") for i in range(net.n)}
    pr = L.kept_listing(net, home)["pruned"].get(hb)
    if pr is None:
        why3.append(f"block {hb} is not a pruned record on the pruning node {home}: its floor is {listings[home]['floor']}")
    if listings[home]["floor"] != s["floor"]:
        why3.append(f"the pruning node's floor is {listings[home]['floor']}, the schedule says {s['floor']}")
    keep("3_home_node_send_deep_mine", merge(judge_accepted(sdb["stdout"], any_lens, "Q0b send via the pruning node"), _v(why3)),
         {"q0b_block": hb, "tip": top["height"], "depth": top["height"] - hb, "floor": listings[home]["floor"], "record_bytes_at_hb": pr, "listings": {str(i): v for i, v in listings.items()}})
    timed("3")

    # ---- (4) at depth, on the archive node, the second node B: S archives Q0
    def receipts(step: str, wallet: str, node: int) -> tuple[list, list[Path]]:
        sent = W.must(f"{step} sent", wallet, "sent")
        names = re.findall(r"^payment (\S+)", sent["stdout"], re.M)
        out = [W.run(f"{step} receipt {n}", wallet, "receipt", n, node=node) for n in names]      # `status` names no payment to a node, so the receipt asks for its evidence
        return out, [Path(m.group(1)) for r in out if (m := re.search(r"Wrote (\S+\.agcreceipt)", r["stdout"]))]

    W.must("4 scan S", "S", "scan", node=arch)
    pre4 = listing_of(wdir, "S")["outbox"]
    st4 = W.must("4 status archives Q0 (archive node, second node)", "S", "status", node=arch, second=second)
    rc4, files4 = receipts("4", "S", arch)
    chk4 = [W.run(f"4 check-receipt {f.name} via node {rcpt} (a pruning node; Q0's block is below its floor)", "S", "check-receipt", str(f), node=rcpt, passphrase=False) for f in files4]
    lst4 = listing_of(wdir, "S")
    why4 = [x for r in rc4 for x in judge_rc(r, "receipt")[1]] + [x for r in chk4 for x in judge_rc(r, "check-receipt")[1]]
    if len(files4) != 1:
        why4.append(f"S has {len(files4)} receipt file(s), wanted exactly Q0's")
    keep("4_archive_at_depth", merge(judge_archived(st4["stdout"], h0, 1, "status on the archive node"), judge_two_nodes_agree(st4["stdout"], "status on the archive node"),
                                     judge_files(lst4, 1, pre4, "S"), _v(why4)), {"receipt_files": [str(f) for f in files4], "listing": lst4})
    timed("4")

    # ---- (5) the same on the home-preset pruning node: T archives Q0b through it
    W.must("5 scan T via the pruning node", "T", "scan", node=home)
    pre5 = listing_of(wdir, "T")["outbox"]
    st5 = W.must("5 status archives Q0b (pruning node, second node C)", "T", "status", node=home, second=rcpt)
    rc5, files5 = receipts("5", "T", home)
    chk5 = [W.run(f"5 check-receipt {f.name} via the pruning node {home}", "T", "check-receipt", str(f), node=home, passphrase=False) for f in files5 + files4]
    scr = W.must("5 scan R via the pruning node", "R", "scan", node=home)
    lr = W.must("5 list R", "R", "list")
    lst5 = listing_of(wdir, "T")
    found5 = {x["height"] for x in parse_found(scr["stdout"])}
    why5 = [x for r in rc5 for x in judge_rc(r, "receipt")[1]] + [x for r in chk5 for x in judge_rc(r, "check-receipt via the pruning node")[1]]
    if len(files5) != 1:
        why5.append(f"T has {len(files5)} receipt file(s), wanted exactly Q0b's")
    if found5 - {h0, hb}:
        why5.append(f"R's scan through the pruning node found payments in unexpected blocks {sorted(found5 - {h0, hb})}")      # R saw Q0 in step 2: this scan may find only Q0b; settled=2 below judges both
    keep("5_home_node_at_depth", merge(judge_archived(st5["stdout"], hb, 1, "status on the pruning node"), judge_two_nodes_agree(st5["stdout"], "status on the pruning node"),
                                       judge_classes(lr["stdout"], s["rewind_cap"], settled=2, who="R after the scan through the pruning node: "), judge_files(lst5, 1, pre5, "T"), _v(why5)),
         {"R_classes": parse_classes(lr["stdout"]), "listing": lst5})
    timed("5")

    # ---- (6) a restore from R's seed, a rescan, the same notes, on the archive node and through the pruning node
    r_list = W.must("6 list R (scanned through the pruning node)", "R", "list")
    r_addr = cr["address"]
    W.must("6 scan R on the archive", "R", "scan", node=arch)
    r_list_a = W.must("6 list R (archive)", "R", "list")
    rr = W.must("6 restore R from its seed", "R2", "restore", stdin=f"{' '.join(cr['words'])}\n{CFG['passphrase']}\n{CFG['passphrase']}\n", passphrase=False)
    W.must("6 scan R2 on the archive", "R2", "scan", node=arch)
    l_a = W.must("6 list R2 (archive)", "R2", "list")
    W.must("6 rescan R2 on the archive", "R2", "rescan", node=arch)
    l_b = W.must("6 list R2 after rescan", "R2", "list")
    W.must("6 rescan R2 through the pruning node", "R2", "rescan", node=home)
    l_c = W.must("6 list R2 after rescan through the pruning node", "R2", "list")
    cb_a = W.run("6 check-blocks R on the archive", "R", "check-blocks", node=arch)
    cb_p = W.run("6 check-blocks R on the pruning node", "R", "check-blocks", node=home)
    addr2 = (RE_ADDRESS.search(rr["stdout"]) or [None, None])[1]
    keep("6_restore_rescan", merge(_v([] if addr2 == r_addr else [f"the restored wallet's address {addr2} is not R's {r_addr}"]),
                                   judge_same_notes(r_list_a["stdout"], l_a["stdout"], "restored R2 against R, archive"), judge_same_notes(r_list_a["stdout"], l_b["stdout"], "R2 after rescan"),
                                   judge_same_notes(r_list_a["stdout"], l_c["stdout"], "R2 after a rescan through the pruning node"), judge_same_notes(r_list["stdout"], r_list_a["stdout"], "R through P against R through A"),
                                   judge_blocks_checked(cb_a, s["tip"], 2), judge_blocks_refused_as_pruned(cb_p)),
         {"R_classes": parse_classes(r_list_a["stdout"]), "R2_classes": parse_classes(l_c["stdout"])})
    timed("6")

    # ---- (7) a reorganisation under the wallet
    base_tip = L.require_single_tip(net, "before the cut", timeout=a.settle)
    if base_tip["height"] != s["reorg_fork_tip"]:
        raise Fail(f"the cut was to start at {s['reorg_fork_tip']}, the tip is {base_tip['height']}")
    W.must("7 scan R before Q", "R", "scan", node=arch)
    list_before = W.must("7 list R before Q", "R", "list")
    W.must("7 scan S before Q", "S", "scan", node=arch)
    state = {"banned": False}
    import concurrent.futures as cf
    pk = net.pk
    live = list(range(net.n))
    why7: list[str] = []
    try:
        state["banned"] = True
        with cf.ThreadPoolExecutor(max_workers=net.n) as ex:
            list(ex.map(lambda i: A.node_cmds(net, i, [f"ban-peer {pk(j)} {CFG['ban_s']}" for j in (secondh if i in first else first)]), live))
        deadline = time.monotonic() + 60
        while True:
            with cf.ThreadPoolExecutor(max_workers=net.n) as ex:
                conns = dict(zip(live, ex.map(lambda i: A.connections(net, i), live)))
            cross = [(i, c["peer"]) for i, cs_ in conns.items() for c in cs_ if c["peer"] is not None and ((i in first) != (c["peer"] in first))]
            if not cross:
                break
            if time.monotonic() > deadline:
                raise Fail(f"cross-half connections survived the bans: {cross[:6]}")
            time.sleep(1)
        timed("7 cut")
        sq = W.must("7 send Q through the first half", "S", "send", "--details-stdin", stdin=details(cr["address"]), node=arch)
        xq = L.mine(net, arch, 1 + CFG["x_blocks_after_q"])      # the node that accepted Q mines, so its own pool holds it
        yb = L.mine(net, miners_b[0], CFG["y_blocks"])
        tx = L.require_single_tip(net, "first half (cut)", nodes=first, timeout=60, want=xq[-1]["hash"])
        ty = L.require_single_tip(net, "second half (cut)", nodes=secondh, timeout=60, want=yb[-1]["hash"])
        hx, hy = L.hash_at(net, arch, s["reorg_q_block"]), L.hash_at(net, secondh[0], s["reorg_q_block"])
        why7 += judge_halves_differ(hx, hy, tx["height"], ty["height"], s)[1]
        L.mark_mass_mining_done(net)      # the fast blocks are over: from here, the heal included, L6 allows no skipped push, and the leg ends on spaced blocks
        res["cut"] = {"first_half_tip": tx, "second_half_tip": ty, "q_block_on_first": hx, "q_block_on_second": hy}
        rq = W.must("7 scan R (Q one block deep)", "R", "scan", node=arch)
        lq = W.must("7 list R (Q arriving)", "R", "list")
        W.must("7 scan S (Q recorded)", "S", "scan", node=arch)
        sq_st = W.must("7 status S (Q in block h)", "S", "status", node=arch)
        why7 += judge_accepted(sq["stdout"], any_lens, "Q send")[1]
        why7 += judge_found(rq["stdout"], s["reorg_q_block"], "R's scan before the heal", depth_words="1 block deep")[1]
        cb, cq = parse_classes(list_before["stdout"]), parse_classes(lq["stdout"])
        if not cb or not cq or cq["arriving_notes"] != cb["arriving_notes"] + 1:
            why7.append(f"R's list should show one more ARRIVING note with Q: {cb} -> {cq}")
        why7 += judge_included_not_archived(sq_st["stdout"], s["reorg_q_block"], "S's status before the heal")[1]
        # heal
        t_heal = time.monotonic()
        with cf.ThreadPoolExecutor(max_workers=net.n) as ex:
            list(ex.map(lambda i: A.node_cmds(net, i, ["unban-all-peers"]), live))
        state["banned"] = False
        dialled = False
        while True:
            ok, t, _ = L.wait_single_tip(net, timeout=5, stable=1.0, want=yb[-1]["hash"])
            if ok:
                break
            if time.monotonic() - t_heal > CFG["dial_after_s"] and not dialled:
                for i in first[:2]:
                    for j in secondh[:2]:
                        A.node_cmds(net, i, [f"dial-peer {pk(j)}"])
                dialled = True
            if time.monotonic() - t_heal > CFG["heal_timeout_s"]:
                raise Fail(f"no convergence on the second half's chain {CFG['heal_timeout_s']} s after the heal: {L.fmt(t)}")
        res["heal"] = {"seconds": round(time.monotonic() - t_heal, 1), "dialled_across_the_cut": dialled, "on": yb[-1]["hash"], "height": ty["height"]}
        timed("7 healed")
    finally:
        if state["banned"]:      # a red between the bans and the heal must not leave the network cut
            A.shield_cleanup()
            for i in range(net.n):
                try:
                    A.node_cmds(net, i, ["unban-all-peers"])
                except Exception:      # noqa: BLE001
                    pass
    rr1 = W.must("7 scan R after the heal", "R", "scan", node=arch)
    la = W.must("7 list R after the heal", "R", "list")
    sr1 = W.must("7 scan S after the heal", "S", "scan", node=arch)
    sst = W.must("7 status S after the heal", "S", "status", node=arch)
    why7 += judge_reorg_received(rr1["stdout"], list_before["stdout"], la["stdout"], s["reorg_q_block"])[1]
    why7 += judge_reorg_sent(sr1["stdout"], sst["stdout"], s["reorg_q_block"])[1]
    # what the wallets say once the chain moves on (recorded, not judged)
    after = L.mine(net, miners_b[0], CFG["after_heal_blocks"], pause_ms=L.LV.PACED_PAUSE_MS)
    L.require_single_tip(net, "after the heal and 2 blocks", timeout=a.settle, want=after[-1]["hash"])
    obs = {"R_scan": W.must("7 observe R_scan", "R", "scan", node=arch)["stdout"], "S_scan": W.must("7 observe S_scan", "S", "scan", node=arch)["stdout"],
           "S_status": W.must("7 observe S_status", "S", "status", node=arch)["stdout"], "R_list": W.must("7 observe R_list", "R", "list")["stdout"]}
    keep("7_reorganisation", _v(why7), {"words_after_the_heal": {"R_scan": rr1["stdout"], "R_list": la["stdout"], "S_scan": sr1["stdout"], "S_status": sst["stdout"]},
                                        "words_before_the_heal": {"R_scan": rq["stdout"], "R_list": lq["stdout"], "S_status": sq_st["stdout"]}, "words_after_two_more_blocks": obs})
    timed("7")
    L.mine_spaced(a, net, res, miners_b[0])
    final = L.require_single_tip(net, "final", timeout=a.settle)
    L.require_healthy(net)
    v, why = verdict(parts)
    res["wallet_live_verdict"] = {"verdict": v, "reasons": why, "by": "the pure judges of wallet_live.py over the wallet's own output and files; never this prose"}
    res["final_tip"] = {"height": final["height"], "hash": final["hash"]}
    if v != "pass":
        raise Fail("wallet-live is RED: " + " | ".join(why[:6]))
    say(L, f"PASS (before the liveness checks): the shipped wallet scanned, sent, was told of a second node, archived at depth {s['rewind_cap'] + 1} through an archive and a pruning node, restored, rescanned and rolled back")


# ---------------------------------------------------------------------------------------------------------------------------------------------
# the driver
# ---------------------------------------------------------------------------------------------------------------------------------------------
def git(*args: str) -> str:
    return subprocess.run(["git", "-C", str(REPO), *args], capture_output=True, text=True).stdout.strip()


def free_mb() -> int:
    for ln in Path("/proc/meminfo").read_text().splitlines():
        if ln.startswith("MemAvailable:"):
            return int(ln.split()[1]) // 1024
    return 0


def drive(build: bool) -> int:
    if free_mb() < CFG["min_free_mb"]:
        print(f"wallet_live: only {free_mb()} MB available, the leg needs {CFG['min_free_mb']}: not run", file=sys.stderr)
        return 2
    env = {**os.environ, "AGC_PLONK_DIR": str(plonk_dir())}
    started = time.time()
    t0 = time.strftime("%Y-%m-%d %H:%M:%S %z")
    down = [str(HERE / "down.sh"), "--quiet"]
    subprocess.run(down, cwd=REPO, check=False)
    code, tail, leg_started = 2, "", False
    try:
        if build:
            flags = os.environ.get("AGC_WALLET_CARGO_FLAGS", "").split()
            wb = subprocess.run(["cargo", "build", "--release", "--locked", *flags], cwd=REPO / "wallet", env=env, capture_output=True, text=True, timeout=7200)
            if wb.returncode != 0:
                tail = f"the wallet build failed: {wb.stderr[-400:]}"
            else:      # the six liveness checks after the leg pay with the example `agc_pay`, which `up.sh --build` does not build; the same features as there
                nb = subprocess.run(["cargo", "build", "--release", "--locked", *os.environ.get("AGC_CARGO_FLAGS", "").split(), "--features", "localnet-foundation-signer",
                                     "-p", "agc_node", "--bins", "--example", "agc_pay"], cwd=REPO / "node", env=env, capture_output=True, text=True, timeout=7200)
                if nb.returncode != 0:
                    tail = f"the node build failed: {nb.stderr[-400:]}"
        if not tail:
            up = subprocess.run([str(HERE / "up.sh"), "--nodes", str(CFG["nodes"]), "--monero", "regtest", "--prune", UP_PRUNE] + (["--build"] if build else []), cwd=REPO, env=env,
                                capture_output=True, text=True, timeout=3600)
            if up.returncode != 0:
                tail = f"up.sh failed: {up.stderr[-400:]}"
            else:
                leg_started = True
                r = subprocess.run([sys.executable, str(HERE / "agc_live.py"), LEG], cwd=REPO, env=env, capture_output=True, text=True, timeout=4 * 3600)
                code, tail = r.returncode, (r.stdout + r.stderr)[-1200:]
    except subprocess.TimeoutExpired as e:       # a hung build, up.sh or leg is recorded, and down.sh and the result file still happen
        code, tail = -1, f"timed out after {e.timeout} s: {' '.join(str(x) for x in e.cmd)[:200]}"
    finally:
        subprocess.run(down, cwd=REPO, check=False)
    run_dir = Path(os.environ.get("AGC_TESTNET_RUN", REPO / "testnet" / "run"))
    found = sorted((p for p in (run_dir / "results").glob("wallet_live_21_28-*.json") if p.stat().st_mtime >= started), key=lambda p: p.stat().st_mtime)
    try:
        doc = json.loads(found[-1].read_text()) if found else {}
    except (OSError, ValueError):                       # an unreadable result is a failed leg, never a crash after down.sh
        doc = {}
    green = code == 0 and doc.get("verdict") == "PASS" and doc.get("liveness_verdict") == "pass" and doc.get("wallet_live", {}).get("wallet_live_verdict", {}).get("verdict") == "pass"
    exe = wallet_exe()
    out = {"leg": LEG, "story": "21.28", "started": t0, "repo_head": git("rev-parse", "HEAD"), "tree_dirty": bool(git("status", "--porcelain", "--", "node", "wallet", "testnet/scripts")),
           "machine": platform.node(), "kernel": platform.release(), "wallet_binary": str(exe), "wallet_binary_sha256": sha256_file(exe) if exe.exists() else None,
           "pass_conditions_before_run": plan()["pass_conditions"], "exit_code": code, "verdict": "pass" if green else ("fail" if (doc or leg_started) else "not_run"),
           "verdict_by": "agc_live.py wallet-live: its pure judges and the six liveness checks; this file copies", "output_tail": tail, "result": doc,
           "scope": SCOPE + " The AGC-16 ten-node cell is filled only by a pass."}
    RESULTS.mkdir(parents=True, exist_ok=True)
    (RESULTS / RESULT_FILE).write_text(json.dumps(out, indent=1, default=str) + "\n")
    print(f"wallet_live: {out['verdict']} (exit {code}); {RESULTS / RESULT_FILE}")
    return 0 if green else 1


def main() -> int:
    ap = argparse.ArgumentParser(description=__doc__, formatter_class=argparse.RawDescriptionHelpFormatter)
    ap.add_argument("--plan", action="store_true", help="print the leg and start nothing")
    ap.add_argument("--json", action="store_true", help="with --plan: one JSON document")
    ap.add_argument("--no-build", action="store_true", help="the run: use the node and wallet binaries already built")
    a = ap.parse_args()
    p = plan()
    bad = plan_problems(p)
    if bad:
        print("wallet_live: " + "; ".join(bad), file=sys.stderr)
        return 2
    if a.plan:
        print_plan(p, a.json)
        return 0
    return drive(build=not a.no_build)


if __name__ == "__main__":
    sys.exit(main())
