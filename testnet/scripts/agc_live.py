#!/usr/bin/env python3
"""Story 2.6h: the live test of the AGC note model on Story 4.1's private network (ten agc_node processes, one regtest monerod).

LocalNet runs the AGC note model, so this replaces the Tari-proxy driver (agcnet.py's mine / assert-single-tip) for AGC. It reuses
agcnet.py's tmux helpers (the nodes' command shells, kill and start) and nothing of its Tari block handling. What it talks to:

  * each agc_node's HTTP query service   GET /get_agc_tip, GET /get_agc_hash_at?height=N   (the AGC chain, read through the driver)
                                         GET /get_tip_info                                  (the LEGACY chain: must never move, or be absent: D-114)
  * the AGC miner  node/target/release/agc_miner  (template through GetAgcBlockTemplate, merge-mining tag into a regtest monerod
    template, SubmitAgcBlock, then the tagged Monero block to monerod)
  * each node's command shell through tmux (ban-peer, unban-all-peers, list-connections, dial-peer)

Commands:  propagate | partition-heal | restart | all            (`all` is these three, and (Story 8.7d) foundation-signer)
           foundation-signer                                    (Story 8.7d, DW-529; also part of `all`: see below)
           payment                                              (Story 3.3d; run on its own, it is not part of `all`)
           mechanism4                                           (Story 8.7; run on its own: the Foundation on ten processes, see below)
           mechanism3                                           (Story 9.4; run on its own: Mechanism 3 on ten processes, see below)
           relay                                                (Story 9.9; run on its own: a payment and an award submitted to a node that does NOT mine)
           sync-pieces                                          (Story 16.25; run on its own: a block above one message crosses `t/agcsync/2`, see below)
           relay-compact                                        (Story 4.7; run on its own: real payments relayed to the pools, mined in ONE block elsewhere, rebuilt from the announcement, see below)
           young-city-cap                                       (Story 11.2, D-209; run on its own, from a CLEAN genesis: the plain 10 % cap on ten processes, see below)
           mvp                                                  (Story 6.0; run on its own, from a CLEAN genesis: the MVP acceptance test, see below; wrapper: mvp_end_to_end.sh)
           term-boundary                                        (Story 10.7, D-208; run on its own, from a CLEAN genesis, ONE leg per network: the Foundation's term decision, see below)
           prune                                                (Story 6.4, D-224; run on its own, from a CLEAN genesis, on `up.sh --prune 1,2,...`: one archive and nine pruned nodes, see below)
           authority-sign                                       (Story 16.7, DW-707; run on its own, from a CLEAN genesis: `agc_sign` signs a Foundation payment and ten nodes take it, see below)
           wallet-live                                          (Story 21.28; run on its own, from a CLEAN genesis, on `up.sh --prune 1,2,...,9`: the shipped `agc-wallet` on ten nodes; driver: wallet_live.py)
           authority-hybrid                                     (Story 23.7, D-844; run on its own, from a CLEAN genesis, on a build with BOTH LocalNet signers: six authority items, each forged half refused; wrapper: authority_hybrid_e2e.sh)

`term-boundary` (Story 10.7, D-208/D-211/D-215; wrapper: term_boundary_e2e.sh) crosses the FIRST term boundary (epoch 300 = height 3,000 at LocalNet's 10-block epoch, by
configuration) on ten processes, in two legs that EACH need a clean genesis (`--tb-legs`). `undecided` is scenario (a): no decision, every node applies the genesis
schedule across the boundary (no seal, nothing removed, the term turns over, a sample of cities equal `phase1_math::entitlement`). `decided` is (b)-(h): a seal and its chunk
offered to a node that does NOT mine (so the items are relayed), mined elsewhere, then REPLACED before the cutoff by a bigger revision of several chunks that lands two a
block and un-names a city; a decision one base unit over the ceiling, a removal sealed before the window, a replayed older revision and a seal after the cutoff are each
refused and change nothing; a node is SIGKILLed and restarted with the decision on disk; a REAL payment naming a removed city is refused after the boundary; a partition forks just before the boundary, both halves cross it, and the heal leaves one tip and one schedule; after it every sampled city's
entitlement on all ten nodes (available - demurrage_in) equals `term_schedule`'s (the model's one copy: this script keeps none), a removed city is frozen, the added city
accrues from its epoch. AGREEMENT and ARITHMETIC only; loopback proves agreement, not propagation; the signer is the LocalNet one (published, worthless).

`prune` (Story 6.4, D-224) runs on a MIXED network (`up.sh --prune 1,2,3,4,5,6,7,8,9`: node 0 is an archive, the rest keep a proofless record of every
block below their rewind floor and answer a request below it `not_found("pruned below F")`). A real payment is mined early; the chain is mined past the floor
(`--target`, default 1,740: the floor is the tip minus 1,440 once the chain is 1,640 long; Story 1.25 doubled the rewind depth, 720 at 120 s); then on EVERY node: one tip and healthy; the archive holds every block whole,
a pruned node holds records below the floor and whole blocks from it up, no more and no fewer; the real payment's block is 751 B a payment on the archive (1,551 B for a first payment)
and 271 B on a pruned node (Story 24.7a, D-907: a flag-0 payment; 1,551 B and 1,071 B with the trailer); a wallet's own scan through a PRUNED node finds the payment (the ciphertexts come from the kept statement); then a pruned node's
data is WIPED and it starts fresh among 1 archive and 8 pruned peers: it must reach the tip with every proof verified. AGREEMENT and BYTES only: loopback
proves no bandwidth, 10 payments a block for 1,000 blocks is NOT run here (that would be ~10,000 real proofs: see `design.md` §9 for what was measured instead).

`mvp` (Story 6.0, wrapper: mvp_end_to_end.sh) is the MVP's acceptance test: ALL FOUR mechanisms, and their interactions, on one fresh network. A person pays a person
in the block that opens epoch 1 (the payment, its demurrage settlement and the Foundation's boundary spill in ONE block); a Z5 city's key signs three awards (an
award signed by another city's key is refused; the monthly cap is probed to the unit); two workers' syncs bind their payees; an unsynced award expires and is pruned
by the Foundation's spill credit; releases pay in the epoch the city is spilled to; a replayed link pays nothing; award x is cancelled after its first tranche; three
tranches sum to the total exactly; the Foundation pays a person (kind 5, submitted to a node that does NOT mine, DW-531); the second Foundation payment rides the
winning half of a partition across an epoch boundary; the year boundary (epoch 12) mints 3,000,000 AGC. Every input is recorded and replayed through
reference/phase1-math's `mvp_replay` (the crate's own Treasury, Award and Foundation arithmetic); at the end ALL 28,414 city counters on EVERY node are diffed to the
unit against that replay, and the block rewards against the emission curve (R-23). `--quick` is the development smoke run (one node is enough). AGREEMENT and ARITHMETIC only.

`young-city-cap` (Story 11.2, D-209) proves the PLAIN 10 % cap (no floor) where the floor used to bind: a Z5 city's first epochs. (b) At epoch 1 the
model's largest award (plus its fee, the 33.33 AGC cap) is accepted and one unit more is refused by the cap, and the cap is then spent; (c) epoch by epoch
the largest acceptable award grows toward the city's income; (d) claiming the maximum in every one of 14 epochs the city is never emptied; (e) a partition
across an epoch boundary heals to one tip and one cap (a node of each half refuses the same unit). Every expected figure is `mvp_replay`'s `probe` (the
crate's own arithmetic): this script keeps no copy of the cap rule. Loopback: agreement and arithmetic, not propagation; nothing is audited (I-9).

`mechanism4` (wrapper: mechanism4_e2e.sh) walks the chain through 97 ten-block epochs and asserts, on all ten processes at every
boundary, byte-identical Foundation state (GetAgcFoundation's digest) equal to an independent Python model: the +3,000,000 AGC at each year
boundary in one block, twelve consecutive 300-city spills and the lap wrap at epoch 94 (through GetAgcCityCounter), then a partition and
heal and a real SIGKILL restart, each across a boundary. AGREEMENT only, never a rate (a 10-block epoch runs demurrage ~2,160x faster) and
never propagation. The payment-with-a-purpose row is Story 8.7d's (D-206: the Foundation's payments are the block's fourth list; Story 6.0's row 4
needs it). It changes no constant and adds no RPC.

`foundation-signer` (Story 8.7d, D-206, DW-529) is the gate of the LocalNet Foundation signer, a PUBLISHED, worthless key behind the
`localnet-foundation-signer` Cargo feature (up.sh --build adds it, and prints that it was on). It checks that the binary the network runs
carries the feature (the key's seed is in it), then starts a node of that SAME binary with `--network testnet` and expects the refusal: it
exits non-zero with the feature's own message, before it makes an identity or opens a database. The ten-node walks run on LocalNet, where the
feature is honoured; this leg is the proof that nothing else does.

`mechanism3` (Story 9.4) is NOT in `all` (the review tool's 10-minute timeout). After a funding walk to epoch 1 it registers two awards from city 11
(signed by the LocalNet city key, Story 9.3), syncs and releases the first across two epochs, has the payee SPEND a released note in a real payment
(`agc_pay build` now selects release notes), partitions the network with the last release in the winning half only, heals, cancels the second award,
registers a standing award and SIGKILL-restarts a node. At every step the award table (`/get_agc_awards` counts and digest) and the counters of both
cities (`GetAgcCityCounter`) are the same on all ten nodes, and every block hash (which binds `note_root`) is compared at the end and after the heal.
AGREEMENT only, never a rate and never propagation: an item reaches ONE node's lane and travels only in the block that carries it (Story 9.9).

`relay` (Story 9.9, D-138) is the first leg that tests PROPAGATION of a payment or an item, and only that: a REAL payment and a signed award are
submitted to a node that never mines; the leg waits until the payment is `pending` on EVERY node (it was forwarded, after admission, to each
peer: method 7 of `t/agcsync/1`), mines ONE block at a different node, and asserts that block carries both: the payment spent on all ten nodes in
that block, the award table (`/get_agc_awards`) live 1 with the same digest on all ten, one block hash. Without the relay the miner's pool is empty
and the block carries neither. A bounded wait, not a retry: a block that misses the award is a FAIL, reported by name.

`payment` is the ten-node leg DW-255 asked of Story 3.3c: a REAL payment (real `nargo`/`bb` proof, built by the real wallet crate through
node/target/release/examples/agc_pay) submitted to ONE node, mined, and then asserted on EVERY node: its nullifier spent, the same block,
the city counter moved by exactly `owed`; a double spend of the same note offered to a SECOND node is refused with that node's own
reason; and the wallet's `confirm` calls the payment that lost `superseded`, never `included` (DW-271).

⚠️ Loopback proves agreement, not propagation, and localnet difficulty is 1 (no proof of work is searched for). Nothing here clears I-9.
"""
from __future__ import annotations

import argparse
import concurrent.futures as cf
import json
import math
import os
import re
import shutil
import subprocess
import sys
import threading
import time
import contextlib
import functools
import hashlib
import urllib.error
import urllib.request
import http.client
from pathlib import Path

sys.path.insert(0, str(Path(__file__).resolve().parent))
import agcnet as A  # noqa: E402  (the tmux helpers and the network description)
import drop_counts as DC  # noqa: E402
import liveness as LV  # noqa: E402  (Story 16.31: the six liveness checks, and the one reader of the node's own numbers)

Fail = A.Fail
say = A.say
BIN = Path(os.environ.get("AGC_NODE_BIN_DIR", A.ROOT / "node" / "target" / "release"))
MINER = BIN / "agc_miner"
PAY = BIN / "examples" / "agc_pay"      # Story 3.3d: the wallet side (cd node && cargo build --release -p agc_node --bins --examples)
# Story 16.31 (D-823): every number the node owns is READ from `agc_node --print-constants --network localnet` once, here, and never typed. A name the node
# does not print fails by name before any network comes up. The numbers the harness owns (a leg's block count, a city id) stay below, on the allowlist of
# `test_liveness.py` with a one-line reason each.
K = LV.node_constants(BIN / "agc_node")
EPOCH_LEN, = LV.need(K, "BLOCKS_PER_EPOCH")                    # LocalNet's epoch
# Story 1.25: a pruned node's floor is tip - REWIND once the chain is RETENTION long (the root window plus the rewind).
REWIND, = LV.need(K, "MAX_REWIND_DEPTH")
RETENTION = LV.need(K, "ROOT_WINDOW_LEN")[0] + REWIND
MATURITY, = LV.need(K, "AGC_COINBASE_MATURITY_LOCALNET")
# Story 6.0: when set (pk, tag_field), every block `mine()` makes without an explicit coinbase pays THIS wallet, so the scenario can read every
# coinbase back through the node's own routes. None everywhere else: every other command's blocks pay the node's fixed localnet output.
MVP_MINE_COINBASE: tuple[str, str] | None = None
CITY = 7
# Story 14.9 (D-234, D-815): the bytes a payment takes on the wire, and the framing of a block's encoding around its payments: the coinbase output (a 32 B key and
# a 32 B tag field) and SEVEN lists, each a u32 LE count then its items (payments, awards, stage actions, cancellations, Foundation payments, term items, then the
# two-input payments, last). This is the layout `hand_block_bytes` (blocks/agc_block/tests.rs) writes field by field; `story_14_9` pins the same sum in process.
# Story 24.7a (D-907, D-909): each shape has TWO lengths. A payment whose flag byte is 1 (a FIRST payment to a payee) carries the 800 B handshake trailer; with flag 0 it
# does not. `agc_pay` keeps no pair state between processes, so it builds a first payment every time; since Story 24.7b (D-901 items 3 and 4) `agc-wallet` keeps its
# pair state in the wallet FILE, so its second payment to a payee is a repeat (751 B) once the first is confirmed, and a restore makes it a first payment again
# (`pair-restore` below reads exactly that). The node prints the smaller of each
# shape as WIRE_ONE_INPUT (751) and WIRE_TWO_INPUT (793) and the larger as `*_FIRST` (1,551 and 1,593). A script accepts either length of a shape and reads the REAL
# length `agc_pay` reports; it never types 751, 793, 1,551 or 1,593.
WIRE_ONE_INPUT, WIRE_TWO_INPUT, WIRE_ONE_INPUT_FIRST, WIRE_TWO_INPUT_FIRST = LV.need(K, "WIRE_ONE_INPUT", "WIRE_TWO_INPUT", "WIRE_ONE_INPUT_FIRST", "WIRE_TWO_INPUT_FIRST")
WIRE_ONE_INPUTS = (WIRE_ONE_INPUT, WIRE_ONE_INPUT_FIRST)       # the lengths a one-input payment may have: flag 0, flag 1
WIRE_TWO_INPUTS = (WIRE_TWO_INPUT, WIRE_TWO_INPUT_FIRST)       # the lengths a two-input payment may have: flag 0, flag 1
WIRE_TRAILER = WIRE_ONE_INPUT_FIRST - WIRE_ONE_INPUT           # the handshake trailer, 800 B; the same on both shapes (checked at the use)
if WIRE_TWO_INPUT_FIRST - WIRE_TWO_INPUT != WIRE_TRAILER:
    raise A.Fail(f"the node's two shapes differ in their trailer: {WIRE_ONE_INPUT_FIRST - WIRE_ONE_INPUT} B and {WIRE_TWO_INPUT_FIRST - WIRE_TWO_INPUT} B (wire_pair.rs has one)")
WIRE_MAX = max(WIRE_ONE_INPUTS + WIRE_TWO_INPUTS)              # the largest a payment is on the wire (the node's MAX_PAYMENT_WIRE_LEN)
BLOCK_COINBASE_BYTES = 64
BLOCK_LIST_COUNTS = 7
BLOCK_LIST_COUNT_BYTES = 4
LOSER_REASON = "NullifierAlreadySpent"     # what a node says to a second payment of a note a block has already spent (agc_payment_e2e.rs)


# --------------------------------------------------------------------------------------------------------------
# reading the AGC chain
# --------------------------------------------------------------------------------------------------------------
def agc_tip(net: A.Net, i: int) -> dict | None:
    """The node's AGC tip, or None if it does not answer (down, restarting) or has no AGC chain. A node behind a DROPPED ssh tunnel (Story 4.8 T2,
    `up.sh --host-plan`) is a named failure, never None."""
    getattr(net, "require_tunnel", lambda _i: None)(i)
    try:
        d = A.http_get(net.nodes[i]["http"] + "/get_agc_tip", timeout=3)
    except (urllib.error.URLError, OSError, ValueError, http.client.HTTPException):
        return None
    if not d.get("agc") or not d.get("has_tip"):
        return None
    return {"height": d["height"], "hash": d["hash"], "health": d["health"]}


def hash_at(net: A.Net, i: int, height: int) -> str:
    # A node bounds its concurrent reads and answers 429 past the bound (a chain of ~1,200 heights, Story 8.7, hits it): back off and retry.
    return A.http_get_agc(net.nodes[i]["http"] + f"/get_agc_hash_at?height={height}", timeout=5)["hash"]


def foundation(net: A.Net, i: int) -> dict | None:
    """Story 8.7c: node `i`'s Foundation state (GET /get_agc_foundation), or None if it does not answer. READ-ONLY; `digest` is a
    convenience for comparing nodes and is not a consensus value."""
    try:
        return A.http_get(net.nodes[i]["http"] + "/get_agc_foundation", timeout=5)
    except (urllib.error.URLError, OSError, ValueError, http.client.HTTPException):
        return None


def require_foundation_agreement(net: A.Net, height: int, nodes: list[int] | None = None) -> dict:
    """Every node answers a Foundation state read AT `height` (with a tip: has_tip false fails even at height 0) and all their digests
    are equal. Raises Fail naming the odd node out; a malformed body is a Fail, never a KeyError."""
    nodes = list(range(net.n)) if nodes is None else nodes
    if not nodes:
        raise Fail("no nodes to compare")
    with cf.ThreadPoolExecutor(max_workers=len(nodes)) as ex:
        reads = dict(zip(nodes, ex.map(lambda i: foundation(net, i), nodes)))
    silent = sorted(i for i, r in reads.items() if r is None)
    if silent:
        raise Fail(f"nodes {silent} did not answer a Foundation read")
    shapeless = sorted(i for i, r in reads.items() if not isinstance(r, dict))
    if shapeless:
        raise Fail(f"nodes {shapeless} answered a Foundation read that is not a JSON object")
    # `type(...) is int`: JSON true would otherwise equal height 1.
    off = {i: r.get("tip_height") for i, r in reads.items()
           if r.get("has_tip") is not True or type(r.get("tip_height")) is not int or r["tip_height"] != height}
    if off:
        raise Fail(f"Foundation reads not at height {height} (or without a tip): {off}")
    digests = {i: r.get("digest") for i, r in reads.items()}
    if any(not isinstance(d, str) or not d for d in digests.values()):
        raise Fail(f"Foundation reads without a digest: {sorted(i for i, d in digests.items() if not isinstance(d, str) or not d)}")
    if len(set(digests.values())) != 1:
        raise Fail("Foundation digests differ at height %d: %s" % (height, {i: d[:8] for i, d in sorted(digests.items())}))
    return next(iter(reads.values()))


def agc_tips(net: A.Net, nodes: list[int] | None = None) -> dict[int, dict | None]:
    nodes = list(range(net.n)) if nodes is None else nodes
    with cf.ThreadPoolExecutor(max_workers=max(1, len(nodes))) as ex:
        return dict(zip(nodes, ex.map(lambda i: agc_tip(net, i), nodes)))


def fmt(t: dict[int, dict | None]) -> str:
    return " ".join(f"n{i}:{v['height']}/{v['hash'][:6]}" if v else f"n{i}:DOWN" for i, v in sorted(t.items()))


TIP_HISTORY: list[tuple[float, str]] = []     # D-137: the readings of the last wait_single_tip, one entry per change


def wait_single_tip(net: A.Net, nodes: list[int] | None = None, timeout: float = 60.0, stable: float = 1.0, want: str | None = None):
    """Poll until every node of `nodes` reports one AGC tip hash (`want`, if given) and keeps doing so for `stable` seconds.
    Returns (ok, tips, seconds waited)."""
    nodes = list(range(net.n)) if nodes is None else nodes
    t0 = time.monotonic()
    since = None
    TIP_HISTORY.clear()
    while True:
        t = agc_tips(net, nodes)
        if not TIP_HISTORY or TIP_HISTORY[-1][1] != fmt(t):      # D-137: keep each CHANGE of reading, so a red names the flapping
            TIP_HISTORY.append((round(time.monotonic() - t0, 1), fmt(t)))
        hashes = {v["hash"] for v in t.values() if v}
        good = all(t.values()) and len(hashes) == 1 and (want is None or hashes == {want})
        if good:
            since = since or time.monotonic()
            if time.monotonic() - since >= stable:
                return True, t, time.monotonic() - t0
        else:
            since = None
        if time.monotonic() - t0 > timeout:
            return False, t, time.monotonic() - t0
        time.sleep(0.25)


def require_single_tip(net: A.Net, what: str, nodes: list[int] | None = None, timeout: float = 60.0, want: str | None = None) -> dict:
    ok, t, waited = wait_single_tip(net, nodes, timeout=timeout, want=want)
    if not ok:
        seen = "; ".join(f"+{s}s {r}" for s, r in TIP_HISTORY[-12:])
        raise Fail(f"{what}: nodes did not settle on one AGC tip within {timeout:.0f}s: {fmt(t)} [readings: {seen}]")
    return next(iter(t.values())) | {"seconds": round(waited, 2)}


def settled_health(net: A.Net, i: int, timeout: float = 30.0) -> dict | None:
    """Story 2.15 (DW-305): the node's AGC tip with its health read AFTER a queued Health refusal has cleared. A restarted node can answer
    `unavailable: ... already queued` or `... no answer to Health within ...` while its first command is still running; that is a node that
    has not YET answered, not a non-healthy one. ONLY those two readings are re-polled; `stuck:`, `poisoned:`, and every other non-healthy
    reading is returned at once, so the leg is not weakened. Returns the last reading if the timeout passes."""
    deadline = time.monotonic() + timeout
    while True:
        t = agc_tip(net, i)
        h = (t or {}).get("health", "")
        queued = h.startswith("unavailable") and ("already queued" in h or "no answer to Health within" in h)
        if t is None or not queued or time.monotonic() >= deadline:
            return t
        time.sleep(0.5)


def require_healthy(net: A.Net, nodes: list[int] | None = None) -> None:
    t = agc_tips(net, nodes)
    for i, v in list(t.items()):
        if v and v["health"].startswith("unavailable"):
            t[i] = settled_health(net, i) or v   # DW-305: only a queued Health refusal is re-polled
    bad = {i: (v or {}).get("health", "DOWN") for i, v in t.items() if not v or v["health"] != "healthy"}
    if bad:
        raise Fail(f"nodes not healthy: {bad}")


def agreement_at_every_height(net: A.Net, nodes: list[int] | None = None) -> dict:
    """Every node's hash at every height 0..tip is the same. Raises Fail on the first disagreement."""
    nodes = list(range(net.n)) if nodes is None else nodes
    t = agc_tips(net, nodes)
    if not all(t.values()):
        raise Fail(f"a node does not answer: {fmt(t)}")
    heights = {v["height"] for v in t.values()}
    if len(heights) != 1:
        raise Fail(f"nodes are at different heights: {fmt(t)}")
    tip_h = heights.pop()
    jobs = [(i, h) for i in nodes for h in range(tip_h + 1)]
    grid: dict[int, dict[int, str]] = {h: {} for h in range(tip_h + 1)}
    gates = {i: threading.Semaphore(4) for i in nodes}      # at most 4 reads in flight at any one node

    def read(ih: tuple[int, int]) -> str:
        with gates[ih[0]]:
            return hash_at(net, *ih)

    with cf.ThreadPoolExecutor(max_workers=16) as ex:
        for (i, h), x in zip(jobs, ex.map(read, jobs)):
            grid[h][i] = x
    bad = [(h, {i: x[:10] for i, x in row.items()}) for h, row in grid.items() if len(set(row.values())) != 1]
    if bad:
        raise Fail(f"nodes disagree at heights: {bad[:5]}")
    return {"tip_height": tip_h, "tip_hash": grid[tip_h][nodes[0]], "headers_compared": len(jobs), "nodes": len(nodes)}


def legacy_heights(net: A.Net) -> dict[int, int | None]:
    """Each node's LEGACY tip height (`/get_tip_info`), read directly: agcnet.tip now reads the AGC route (D-114). On a node that runs
    the AGC note model it never leaves the Tari genesis. None = the route is ABSENT: a 404, or the connection refused, which after
    Story 2.6w is the expected answer. Anything else (a 500, a timeout, a 200 without a height) is not absence, and an unreadable
    control is not a passing one: it raises Fail naming the node."""
    out = {}
    for i in range(net.n):
        try:
            d = A.http_get(net.nodes[i]["http"] + "/get_tip_info", timeout=3)
        except urllib.error.HTTPError as e:
            if e.code != 404:
                raise Fail(f"negative control: node {i}'s legacy /get_tip_info answered HTTP {e.code}, neither a height nor absent") from e
            out[i] = None
            continue
        except (urllib.error.URLError, OSError) as e:
            if not isinstance(getattr(e, "reason", e), ConnectionRefusedError):
                raise Fail(f"negative control: node {i}'s legacy /get_tip_info is unreadable ({e}), neither a height nor absent") from e
            out[i] = None
            continue
        except (ValueError, http.client.HTTPException) as e:
            raise Fail(f"negative control: node {i}'s legacy /get_tip_info gave no readable answer ({e})") from e
        m = d.get("metadata") if isinstance(d, dict) else None
        h = m.get("best_block_height") if isinstance(m, dict) else None
        if not isinstance(h, int):
            raise Fail(f"negative control: node {i}'s legacy /get_tip_info answered 200 without a height: {d!r:.120}")
        out[i] = h
    return out


def legacy_verdict(h: dict[int, int | None]) -> str:
    """The negative control's verdict in words: "legacy surface absent" when no node answers the legacy route, and the nodes named
    on each side when some answer and some do not."""
    absent = sorted(i for i, x in h.items() if x is None)
    if len(absent) == len(h):
        return "legacy surface absent"
    if not absent:
        return "legacy tips at the Tari genesis"
    return f"legacy tips at the Tari genesis on nodes {sorted(i for i in h if i not in absent)}; legacy surface absent on nodes {absent}"


def require_legacy_unmoved(net: A.Net) -> dict:
    """Passes in BOTH worlds: a legacy route that answers must report the Tari genesis (height 0); an absent route also passes."""
    h = legacy_heights(net)
    moved = {i: x for i, x in h.items() if x not in (0, None)}
    if moved:
        raise Fail(f"a legacy tip advanced on a node that runs the AGC note model: {moved}")
    return h


# --------------------------------------------------------------------------------------------------------------
# mining
# --------------------------------------------------------------------------------------------------------------
MINE_RACE_TEXT = "cannot follow the tip"
MINE_MAX_RETRIES = 3
MINE_RETRY_PAUSE_S = 2.0
MINED: list[tuple[int, str]] = []   # Story 16.31: (height, hash) of every block `mine()` returned this run, in order
MINE_RETRIES: list[dict] = []  # Story 16.12: every retry of `mine()` in this run; main() writes it into the result as `mine_retries`


def mine(net: A.Net, node: int, blocks: int, pause_ms: int = 0, check: bool = True, coinbase: tuple[str, str] | None = None, extra: list[str] | None = None,
         timeout: float | None = None) -> list[dict]:
    """Run agc_miner against `node` for `blocks` blocks. Returns one dict per mined block. `coinbase` is a wallet's (pk, tag_field), each 64
    hex characters (Story 3.3d): the blocks then pay that wallet instead of the node's fixed localnet output. `extra` (Story 19.17b) is appended to the
    miner's arguments as given, e.g. `["--difficulty", "2", "--stamp", "spacing:30"]` (the solver and a stamp mode); every existing caller passes none. `timeout`
    (Story 19.17b) raises the time limit of one miner call for blocks of real work (a block costs about its target in hashes); it never lowers the default."""
    if not MINER.exists():
        raise Fail(f"{MINER} is missing: build it (cd node && cargo build --release -p agc_node --bins)")
    cmd = [str(MINER), "--fail-fast", "--grpc", f"http://127.0.0.1:{net.nodes[node]['grpc']}", "--network", "localnet", "--miner-index", str(node % 250),
           "--blocks", str(blocks), "--monerod", net.monerod, "--xmr-addr", net.xmr_addr, "--pause-ms", str(pause_ms)]
    coinbase = coinbase or MVP_MINE_COINBASE
    if coinbase:
        cmd += ["--coinbase-pk", coinbase[0], "--coinbase-tag", coinbase[1]]
    cmd += list(extra or [])
    # A miner that hangs (a node or monerod that accepts and never answers) must fail the run by name, not hang it.
    limit = max(120.0, 60.0 * blocks, float(timeout or 0))
    rows: list[dict] = []
    retries = 0
    while True:
        owed = blocks - len(rows)
        run_cmd = cmd[:cmd.index("--blocks") + 1] + [str(owed)] + cmd[cmd.index("--blocks") + 2:]
        try:
            r = subprocess.run(run_cmd, capture_output=True, text=True, timeout=limit)
        except subprocess.TimeoutExpired as e:
            raise Fail(f"agc_miner against node {node} did not finish {blocks} block(s) within {limit:.0f}s") from e
        rows += [json.loads(line) for line in r.stdout.splitlines() if line.startswith("{")]
        # Story 16.12 (DW-277 (1)): the mining race. `agc_miner` builds a template, a block from another miner lands first, and the miner
        # exits with the engine's "a block at height N cannot follow the tip": the work is not wrong, the tip moved. Re-run for the blocks
        # still owed, at most MINE_MAX_RETRIES times, and count each retry in the result. Any other failure is not retried, and a caller that
        # asked for `check=False` (the burst, where losing the race is the point) is never retried.
        if check and r.returncode != 0 and MINE_RACE_TEXT in r.stderr and len(rows) < blocks and retries < MINE_MAX_RETRIES:
            retries += 1
            MINE_RETRIES.append({"node": node, "owed": blocks - len(rows), "retry": retries})
            say(f"mine: node {node} lost the race ({MINE_RACE_TEXT}); retry {retries}/{MINE_MAX_RETRIES} for {blocks - len(rows)} block(s)")
            time.sleep(MINE_RETRY_PAUSE_S)
            continue
        break
    if check and r.returncode != 0:
        raise Fail(f"agc_miner against node {node} failed after {len(rows)} block(s): {r.stderr.strip()[-400:]}")
    for row_ in rows:      # Story 16.31: L1's `want` is the highest block this run mined (a forking leg's winner is the longer side)
        if isinstance(row_.get("height"), int) and isinstance(row_.get("hash"), str):
            MINED.append((row_["height"], row_["hash"]))
    return rows


# --------------------------------------------------------------------------------------------------------------
# Story 16.31 (D-823): every leg ends on the six liveness checks of liveness.py (`@ends_on_liveness`), with named checkpoints inside a leg
# --------------------------------------------------------------------------------------------------------------
RUN_LIVENESS: dict[str, dict] = {}       # "<leg>" (its end) and "<leg>@<checkpoint>" -> the block `liveness.end_of_leg` returned; main() writes it into the result
LEG_INPUT: dict[str, dict] = {}          # what a leg tells its end-of-leg checks: {"l3": {...}, "l2_row": {...}, "skips": {check: reason}, "l1_excluded": {...}}
LOG_MARKS: dict[int, int] = {}           # node -> size of its file log when the running leg began: L4 reads what was logged since


def node_log(net: A.Net, i: int) -> Path:
    """The node's FILE log (the console pane shows warnings only); it survives a wipe of the node's `data`."""
    return Path(net.nodes[i]["dir"]) / "localnet" / "log" / "base_node" / "base_layer.log"


DROP_MARKS: dict[int, dict | None] = {}  # node -> its drop counters when the running leg began (counters run from the node's start)
MINED_MARK: set[str] = set()             # the blocks mined before the running leg: what THIS leg mined bounds what an attack leg may skip
PACED_MARKS: dict[int, dict] = {}        # node -> its drop counters when the running leg's mass mining ended (empty in a leg that does none)


def mined_hashes() -> set[str]:
    """Every block this run mined. Run as a script this module is `__main__`, and agc_attack mines through a second `agc_live` with its own list: both are read."""
    other = getattr(sys.modules.get("agc_live"), "MINED", [])
    return {h for _, h in MINED} | {h for _, h in other}


def mark_logs(net: A.Net) -> None:
    """The leg's start: the size of each log (L4), each node's drop counters (L6) and the blocks mined so far."""
    MINED_MARK.clear()
    MINED_MARK.update(mined_hashes())
    DROP_MARKS.clear()
    PACED_MARKS.clear()
    A.STOPS.clear()
    for i in range(net.n):
        DROP_MARKS[i] = drop_reading(net, i)
        p = node_log(net, i)
        try:
            LOG_MARKS[i] = p.stat().st_size if p.exists() else 0
        except OSError:
            LOG_MARKS[i] = 0


def log_since_mark(net: A.Net, i: int) -> str | None:
    p = node_log(net, i)
    if not p.exists():
        return None
    data = p.read_bytes()
    start = LOG_MARKS.get(i, 0)
    return data[start if start <= len(data) else 0:].decode(errors="replace")      # a rotated (shorter) log is read whole


def miner_running() -> bool:
    return subprocess.run(["pgrep", "-x", "agc_miner"], capture_output=True).returncode == 0


def drop_reading(net: A.Net, i: int) -> dict | None:
    """Node `i`'s drop counters since its start (drop_counts.read), or None when it does not answer or is too old to have them."""
    try:
        return DC.read(grpc_of(net, i))
    except DC.NotAllowed as e:
        raise Fail(str(e)) from e


def read_drop_counters(net: A.Net, i: int) -> dict | None:
    """Story 16.30's drop counters of node `i` SINCE THE LEG BEGAN, or None (L6 then says `not available: no drop counters`)."""
    now = drop_reading(net, i)
    if now is None:
        return None
    moved, restarted = DC.since_mark(now, DROP_MARKS.get(i), log_since_mark(net, i))
    if restarted:
        say(f"  node {i} restarted during the leg: its counters are the new process's, the old one's from its log warnings only")
    return moved


def mark_mass_mining_done(net: A.Net) -> None:
    """Read each node's drop counters once the fast blocks are mined. L6 judges the counters that speed explains on what is added after this."""
    time.sleep(LV.need(K, "AGC_BLOCK_RELAY_SEND_DEADLINE_MS")[0] / 1000)      # a push of a fast block still in flight ends within its deadline
    PACED_MARKS.clear()
    for i in range(net.n):
        now = drop_reading(net, i)
        if now is not None:
            PACED_MARKS[i] = now


def read_added_drop_counters(net: A.Net, i: int) -> dict | None:
    """What node `i`'s counters gained since `mark_mass_mining_done`, or None when it was not read then or does not answer now. A node restarted since
    counts from 0: everything its new process counted."""
    mark = PACED_MARKS.get(i)
    now = drop_reading(net, i) if mark is not None else None
    return None if now is None else DC.since_mark(now, mark, None)[0]


def mine_spaced(a: argparse.Namespace, net: A.Net, res: dict, node: int) -> None:
    """The end of a leg that mass-mined: a few blocks at a pace at which no node has a reason to skip a push."""
    say(f"  {LV.PACED_BLOCKS} more blocks at node {node}, {LV.PACED_PAUSE_MS / 1000:.0f} s apart")
    rows = mine(net, node, LV.PACED_BLOCKS, pause_ms=LV.PACED_PAUSE_MS)
    if len(rows) != LV.PACED_BLOCKS:
        raise Fail(f"agc_miner printed {len(rows)} of {LV.PACED_BLOCKS} spaced blocks")
    fin = require_single_tip(net, "after the spaced blocks", timeout=a.settle, want=rows[-1]["hash"])
    res["spaced_blocks"] = {"node": node, "blocks": len(rows), "pause_ms": LV.PACED_PAUSE_MS, "tip_height": fin["height"]}


def live_readers(net: A.Net) -> dict:
    return {"tips": lambda nodes: agc_tips(net, list(nodes)), "foundation": lambda i: foundation(net, i),
            "counters": lambda nodes: all_city_counters(net, list(nodes)),
            "status": lambda i, pid: pay("status", "--payment", pid, "--node", grpc_of(net, i)), "miner_active": miner_running,
            "log": lambda i: log_since_mark(net, i), "drops": lambda i: read_drop_counters(net, i),
            "drops_added": lambda i: read_added_drop_counters(net, i),
            "stops": lambda: list(A.STOPS)}


def last_mined() -> str | None:
    """The highest block this run mined, the last of equal heights: a forking leg's winner is the longer side, and a plain leg's is its last block."""
    return max(reversed(MINED), key=lambda hh: hh[0])[1] if MINED else None


def record_liveness(key: str, block: dict) -> None:
    RUN_LIVENESS[key] = block
    say(f"  liveness {key}: {block['verdict']}" + (f" (not available: {', '.join(block['not_available'])})" if block["not_available"] else "")
        + (f" (skipped by name: {', '.join(sorted(block['skipped']))})" if block["skipped"] else ""))


def end_leg(a, net: A.Net, leg: str, checkpoint: str = "end") -> dict:
    """Run the liveness checks the leg has not skipped by name, record the block under `leg` (or `leg@checkpoint`), and raise a Fail naming each failed check."""
    inp = LEG_INPUT.get(leg, {})
    bounds = LV.attack_bounds_for(leg, len(mined_hashes() - MINED_MARK), net.n) | inp.get("attack_bounds", {})
    block = LV.end_of_leg(leg, K, live_readers(net) | {"outer_timeout": getattr(a, "timeout", 30.0) * 4}, want=last_mined(), nodes=list(range(net.n)),
                          skips=inp.get("skips"), l1_excluded=inp.get("l1_excluded"), l3=inp.get("l3"), l2_row=inp.get("l2_row"), l2=inp.get("l2"),
                          attack_bounds=bounds, checkpoint=checkpoint)
    record_liveness(leg if checkpoint == "end" else f"{leg}@{checkpoint}", block)
    if block["failed"]:
        raise Fail(LV.failure_line(block))
    return block


def liveness_l2(net: A.Net, leg: str, payments: list[dict], refusals: dict | None = None) -> dict:
    """The L2 checkpoint of a leg that offers a payment to ONE node: no miner may be running (the leg has not mined yet), and every node must hold the payment
    `pending` within T, or refuse it by a named reason. The row is kept for the leg's end block and a red names the payment and the node."""
    row_ = LV.l2_relay(K, payments, list(range(net.n)), live_readers(net)["status"], miner_running, refusals)
    LEG_INPUT.setdefault(leg, {})["l2_row"] = row_
    bad = row_["status"] == LV.FAILED
    RUN_LIVENESS[f"{leg}@L2"] = {"leg": leg, "checkpoint": "L2", "scope": LV.SCOPE, "checks": {"L2": row_}, "skipped": {}, "not_available": [],
                                 "failed": ["L2"] if bad else [], "verdict": "fail" if bad else "pass"}
    say(f"  liveness L2 ({leg}): {row_['status']}, {len(payments)} payment(s) on {net.n} nodes, T {row_['T_s']} s")
    if bad:
        raise Fail(f"liveness L2 ({leg}, quiet window): {row_.get('detail', 'failed')}")
    return row_


def ends_on_liveness(leg: str, checkpoint: str = "end"):
    """Decorator for a `cmd_*` leg: it marks the logs when the leg begins and ends on `end_leg` when it returns, so no leg ends without the checks."""
    def deco(fn):
        @functools.wraps(fn)
        def run(a, net, res, *rest):
            mark_logs(net)
            LEG_INPUT.pop(leg, None)
            # the restart leg's own stops are recorded (L4/L6 excuse the boxes of them); pow-legs records those of C and E-reorg itself
            with A.recording_stops(leg) if leg == "restart" else contextlib.nullcontext():
                fn(a, net, res, *rest)
            end_leg(a, net, leg, checkpoint)
        run.liveness_leg = leg
        return run
    return deco


def expected_block_bytes(header_bytes: int, one_input: int, two_input: int, first_payments: int = 0) -> int:
    """The bytes of a block that carries `one_input` one-input payments, `two_input` two-input payments and nothing else: its measured header, its coinbase output,
    the seven list counts, and the payments (neither list prefixes an item with a length). `first_payments` of the payments (either shape) are FIRST payments, flag 1:
    each carries the 800 B trailer on top of its shape's flag-0 length (751 or 793)."""
    if not 0 <= first_payments <= one_input + two_input:
        raise Fail(f"{first_payments} first payments in a block of {one_input + two_input} payments")
    return (header_bytes + BLOCK_COINBASE_BYTES + BLOCK_LIST_COUNTS * BLOCK_LIST_COUNT_BYTES
            + one_input * WIRE_ONE_INPUT + two_input * WIRE_TWO_INPUT + first_payments * WIRE_TRAILER)


def require_block_bytes(row: dict, one_input: int, two_input: int, what: str, first_payments: int | None = None) -> dict:
    """Story 14.9: the block `agc_miner` printed weighs EXACTLY what the frozen layout says, and carries the payments we think it does. The row's `block_bytes` is the
    length of the block the miner submitted, measured by the tool that built it; its hash binds `body_root`, so every node's copy is these bytes.
    Story 24.7a: a payment is 751/793 B, or 800 B more when its flag is 1. With `first_payments` given the block must weigh exactly that; with None (a wallet that
    builds first payments, the usual case) the block must weigh the flag-0 sum plus a WHOLE number of trailers, no more than one a payment, and the number it
    implies is returned as `first_payments`."""
    for k in ("block_bytes", "header_bytes", "payments", "two_input_payments", "other_list_items"):
        if not isinstance(row.get(k), int):
            raise Fail(f"{what}: the miner's row has no measured {k!r} (an agc_miner older than Story 14.9?): {row}")
    if row["other_list_items"] != 0:
        raise Fail(f"{what}: the block carries {row['other_list_items']} item(s) in the other lists, so the payments-only formula does not apply")
    if (row["payments"], row["two_input_payments"]) != (one_input, two_input):
        raise Fail(f"{what}: the block carries {row['payments']} one-input and {row['two_input_payments']} two-input payment(s), expected {one_input} and {two_input}")
    base = expected_block_bytes(row["header_bytes"], one_input, two_input)
    if first_payments is None:
        extra, rem = divmod(row["block_bytes"] - base, WIRE_TRAILER)
        if rem or not 0 <= extra <= one_input + two_input:
            raise Fail(f"{what}: the block measures {row['block_bytes']} B, the layout says {base} B plus a whole number (0 to {one_input + two_input}) of {WIRE_TRAILER} B "
                       f"trailers (header {row['header_bytes']} + coinbase {BLOCK_COINBASE_BYTES} + {BLOCK_LIST_COUNTS} counts x {BLOCK_LIST_COUNT_BYTES} + "
                       f"{one_input} x {WIRE_ONE_INPUT} + {two_input} x {WIRE_TWO_INPUT})")
        first_payments = extra
    want = expected_block_bytes(row["header_bytes"], one_input, two_input, first_payments)
    if row["block_bytes"] != want:
        raise Fail(f"{what}: the block measures {row['block_bytes']} B, the layout says {want} B (header {row['header_bytes']} + coinbase {BLOCK_COINBASE_BYTES} + "
                   f"{BLOCK_LIST_COUNTS} counts x {BLOCK_LIST_COUNT_BYTES} + {one_input} x {WIRE_ONE_INPUT} + {two_input} x {WIRE_TWO_INPUT} + {first_payments} x {WIRE_TRAILER} trailer)")
    return {"block_bytes": row["block_bytes"], "header_bytes": row["header_bytes"], "one_input": one_input, "two_input": two_input,
            "first_payments": first_payments, "formula_bytes": want}


def first_payments_in(*wire_bytes: int) -> int:
    """How many of these payments (by the length `agc_pay` reported) are FIRST payments, flag 1, with the 800 B trailer: what `require_block_bytes` is told when the
    block's payments are known."""
    return sum(1 for w in wire_bytes if w in (WIRE_ONE_INPUT_FIRST, WIRE_TWO_INPUT_FIRST))


def require_wire_bytes(got: int, want: int | tuple[int, ...], what: str) -> None:
    """The payment is one of the lengths its shape allows (Story 24.7a, D-907: `WIRE_ONE_INPUTS` or `WIRE_TWO_INPUTS`; a bare int is one allowed length)."""
    allowed = (want,) if isinstance(want, int) else tuple(want)
    if got not in allowed:
        raise Fail(f"{what}: {got} B on the wire, the frozen layout says {' or '.join(str(w) for w in allowed)} B (D-907)")


def require_node_constants() -> dict:
    """Story 14.9, Story 16.31: the per-block figures this script derives from the node's numbers (a block-counted constant 1.25 moved) are asserted against each other by
    name, so a drift fails with the constant's name and not with a leg that merely stops agreeing. The numbers themselves come from `agc_node --print-constants`
    (`K`), not from the node's source. `docs/mechanisms.md` section 2 is the definition; the node's constants are what runs."""
    got = dict(zip(names := ("MAX_REWIND_DEPTH", "ROOT_WINDOW_LEN", "AGC_COINBASE_MATURITY_LOCALNET", "AGC_COINBASE_MATURITY_MAINNET"), LV.need(K, *names)))
    if got["MAX_REWIND_DEPTH"] != REWIND:
        raise Fail(f"MAX_REWIND_DEPTH is {got['MAX_REWIND_DEPTH']} in the node, this script's REWIND is {REWIND}: a module name drifted from what the node printed")
    if got["AGC_COINBASE_MATURITY_LOCALNET"] != MATURITY:
        raise Fail(f"AGC_COINBASE_MATURITY_LOCALNET is {got['AGC_COINBASE_MATURITY_LOCALNET']} in the node, this script's MATURITY is {MATURITY}")
    if got["ROOT_WINDOW_LEN"] + got["MAX_REWIND_DEPTH"] != RETENTION:
        raise Fail(f"ROOT_WINDOW_LEN ({got['ROOT_WINDOW_LEN']}) + MAX_REWIND_DEPTH ({got['MAX_REWIND_DEPTH']}) is not this script's RETENTION ({RETENTION})")
    if got["AGC_COINBASE_MATURITY_MAINNET"] != got["MAX_REWIND_DEPTH"]:
        raise Fail(f"mainnet's coinbase maturity ({got['AGC_COINBASE_MATURITY_MAINNET']}) is not MAX_REWIND_DEPTH ({got['MAX_REWIND_DEPTH']}), which mechanisms.md section 2 says it equals")
    doc = (A.ROOT / "docs" / "mechanisms.md").read_text()
    row = next((l for l in doc.splitlines() if l.startswith("| `MAX_REWIND_DEPTH`")), "")
    if not re.search(rf"\*\*{re.escape(str(got['MAX_REWIND_DEPTH'])[:-3])}[\s\u00a0\u202f,]?{str(got['MAX_REWIND_DEPTH'])[-3:]}\*\*", row):
        raise Fail(f"docs/mechanisms.md section 2 does not define MAX_REWIND_DEPTH as the node's {got['MAX_REWIND_DEPTH']}: one of them moved, and the other must be re-derived from it")
    return got


def still_in_chain(rows: list[dict], hash_at_height) -> list[str]:
    """The hashes of `rows` (blocks a losing side mined) that a node's chain still holds at their own height."""
    return [r["hash"] for r in rows if hash_at_height(r["height"]) == r["hash"]]


def monero_summary(rows: list[dict]) -> dict:
    out: dict[str, int] = {}
    for r in rows:
        k = "accepted" if r["monerod"] == "accepted" else "other"
        out[k] = out.get(k, 0) + 1
    return out


def require_monerod_accepted_all(rows: list[dict], what: str) -> None:
    refused = [f"{r['height']}: {r['monerod']}" for r in rows if r["monerod"] != "accepted"]
    if refused:
        raise Fail(f"monerod did not accept every Monero block carrying {what}: {'; '.join(refused)[:400]}")


# --------------------------------------------------------------------------------------------------------------
# propagate
# --------------------------------------------------------------------------------------------------------------
@ends_on_liveness("propagate")
def cmd_propagate(a: argparse.Namespace, net: A.Net, res: dict) -> None:
    if a.sequential < 1:
        raise Fail("--sequential must be at least 1")
    say(f"propagate: {a.sequential} blocks one at a time from node {a.miner}, then {a.concurrent} from three nodes at once")
    require_healthy(net)
    start = require_single_tip(net, "start", timeout=60)
    res["start"] = start
    lat = []
    rows_all = []
    for k in range(a.sequential):
        rows = mine(net, a.miner, 1)
        if not rows:
            raise Fail(f"agc_miner at node {a.miner} printed no block (block {k + 1} of {a.sequential})")
        rows_all += rows
        row = rows[0]
        ok, t, waited = wait_single_tip(net, timeout=a.timeout, want=row["hash"], stable=0.0)
        if not ok:
            raise Fail(f"block {row['height']} ({row['hash'][:10]}) mined at node {a.miner} did not reach every node within {a.timeout:.0f}s: {fmt(t)}")
        if row["degraded"]:
            raise Fail(f"block {row['height']}: the template was degraded")
        lat.append(waited)
    say(f"  every one of {a.sequential} blocks reached all {net.n} nodes; propagation {min(lat):.1f}..{max(lat):.1f} s (poll interval 2 s)")
    res["sequential"] = {"blocks": a.sequential, "propagation_s": [round(x, 2) for x in lat], "monerod": monero_summary(rows_all)}
    # One miner, one block at a time: every tagged Monero block extends monerod's tip, so each must be accepted. (The concurrent,
    # partition and restart phases record monerod's answer and do not require it: two miners can build on one Monero tip.)
    require_monerod_accepted_all(rows_all, "the sequential blocks")

    miners = sorted({a.miner, net.n // 3, (2 * net.n) // 3})
    out: dict[int, list[dict]] = {}
    errs: list[str] = []

    def work(m: int) -> None:
        try:
            out[m] = mine(net, m, a.concurrent, pause_ms=300)
        except Exception as e:  # noqa: BLE001
            errs.append(f"node {m}: {e}")

    ths = [threading.Thread(target=work, args=(m,)) for m in miners]
    [t.start() for t in ths]
    [t.join() for t in ths]
    if errs:
        raise Fail("; ".join(errs))
    # Three miners that finish at the same height leave three tips of EQUAL weight, and equal weight is a tie nobody breaks until a
    # block is mined on one of them (as on any longest-chain network). So: record the split, mine ONE more block, and the network
    # must converge on it (a reorg of at most the concurrent depth on the nodes whose tip lost).
    res_split = len({v["hash"] for v in agc_tips(net).values() if v})
    tie_rows = mine(net, a.miner, 1)
    if not tie_rows:
        raise Fail(f"agc_miner at node {a.miner} printed no tiebreaker block")
    tie = tie_rows[0]
    final = require_single_tip(net, "after the tiebreaker block", timeout=a.settle, want=tie["hash"])
    agree = agreement_at_every_height(net)
    res["concurrent"] = {"miners": miners, "blocks_each": a.concurrent, "distinct_tips_before_tiebreaker": res_split,
                         "settled_s": final["seconds"], "agreement": agree,
                         "monerod": monero_summary([r for rows in out.values() for r in rows] + tie_rows)}
    say(f"  three nodes mined at once ({res_split} distinct tips at the end); one tiebreaker block and the network settled on one tip at "
        f"height {agree['tip_height']} in {final['seconds']} s; {agree['headers_compared']} hashes compared, all equal")
    res["legacy_tips_after"] = require_legacy_unmoved(net)
    require_healthy(net)
    say(f"  negative control: {legacy_verdict(res['legacy_tips_after'])}; every engine reports healthy")


# --------------------------------------------------------------------------------------------------------------
# partition / heal / deep reorg
# --------------------------------------------------------------------------------------------------------------
@ends_on_liveness("partition-heal")
def cmd_partition_heal(a: argparse.Namespace, net: A.Net, res: dict) -> None:
    half_a, half_b = net.half("a"), net.half("b")
    ma, mb = half_a[0], half_b[0]
    state = {"banned": False}
    try:
        _partition(a, net, res, half_a, half_b, ma, mb, state)
    finally:
        if state["banned"]:
            A.shield_cleanup()
            say("the run ended while the network was partitioned: lifting the bans")
            try:
                A.lift_bans(net)
            except Exception as e:  # noqa: BLE001
                say(f"WARNING: could not lift the bans ({e}); they expire in {A.BAN_SECONDS} s")


def _partition(a, net, res, half_a, half_b, ma, mb, state) -> None:
    if getattr(a, "past_cap", False):      # Story 16.17 (T2): depths from the node's constants, not typed
        import agc_attack
        agc_attack.past_cap_arguments(a)
    if a.blocks_b <= a.blocks_a:
        raise Fail(f"--blocks-b ({a.blocks_b}) must exceed --blocks-a ({a.blocks_a}): half B must be the heavier side")
    say(f"partition-heal: {half_a} | {half_b}; A mines {a.blocks_a}, B mines {a.blocks_b} (a reorg of depth {a.blocks_a} on every A node)")
    base = require_single_tip(net, "before the partition", timeout=60)
    h0 = base["height"]
    res["fork_point"] = {"height": h0, "hash": base["hash"]}
    t0 = time.monotonic()
    state["banned"] = True
    with cf.ThreadPoolExecutor(max_workers=net.n) as ex:
        list(ex.map(lambda i: A.node_cmds(net, i, [f"ban-peer {net.pk(j)} {A.BAN_SECONDS}" for j in (half_b if i in half_a else half_a)]), range(net.n)))
    deadline = time.monotonic() + 90
    while True:
        with cf.ThreadPoolExecutor(max_workers=net.n) as ex:
            conns = dict(zip(range(net.n), ex.map(lambda i: A.connections(net, i), range(net.n))))
        cross = [(i, c["peer"]) for i, cs in conns.items() for c in cs if c["peer"] is not None and ((i in half_a) != (c["peer"] in half_a))]
        if not cross:
            break
        if time.monotonic() > deadline:
            raise Fail(f"cross-half connections survived the bans: {cross[:6]}")
        time.sleep(1)
    res["partition_established_s"] = round(time.monotonic() - t0, 1)
    say(f"  no cross-half connection left ({res['partition_established_s']} s)")
    hook0 = getattr(a, "on_partitioned", None)      # Story 9.9 (D-140): a caller may offer an item to one half now that no cross-half connection is left
    if hook0:
        hook0()

    out: dict = {}
    errs: list[str] = []

    def side(name: str, node: int, blocks: int) -> None:
        try:
            out[name] = mine(net, node, blocks, pause_ms=100)
        except Exception as e:  # noqa: BLE001
            errs.append(f"half {name}: {e}")

    ths = [threading.Thread(target=side, args=("a", ma, a.blocks_a)), threading.Thread(target=side, args=("b", mb, a.blocks_b))]
    [t.start() for t in ths]
    [t.join() for t in ths]
    if errs:
        raise Fail("; ".join(errs))
    sa = require_single_tip(net, "half A", half_a, timeout=90)
    sb = require_single_tip(net, "half B", half_b, timeout=90)
    if sa["hash"] == sb["hash"] or sa["height"] != h0 + a.blocks_a or sb["height"] != h0 + a.blocks_b:
        raise Fail(f"the halves did not diverge as expected: A {sa} B {sb}")
    res["diverged"] = {"a": sa, "b": sb}
    if getattr(a, "past_cap", False):
        mark_mass_mining_done(net)
    say(f"  diverged: A at {sa['height']} ({sa['hash'][:10]}) | B at {sb['height']} ({sb['hash'][:10]}): B is heavier")
    hook = getattr(a, "on_diverged", None)       # Story 8.7: a caller may look at each half before the heal (default: nothing)
    if hook:
        hook(net, half_a, half_b, sa, sb, res)

    t_heal = time.monotonic()
    A.lift_bans(net)
    state["banned"] = False
    if getattr(a, "past_cap", False):
        import agc_attack
        agc_attack.past_cap_recovery(a, net, res, half_a, half_b, sa, sb, out["a"], h0, t_heal)
        mine_spaced(a, net, res, mb)
        return
    dialled = False
    while True:
        ok, t, _ = wait_single_tip(net, timeout=5, stable=1.0, want=sb["hash"])
        if ok:
            break
        if time.monotonic() - t_heal > a.dial_after and not dialled:
            say(f"  {a.dial_after:.0f} s and still split: dialling across the cut")
            for i in half_a[:2]:
                for j in half_b[:2]:
                    A.node_cmds(net, i, [f"dial-peer {net.pk(j)}"])
            dialled = True
        if time.monotonic() - t_heal > a.heal_timeout:
            raise Fail(f"no convergence {a.heal_timeout:.0f}s after healing: {fmt(t)}")
    res["heal_to_convergence_s"] = round(time.monotonic() - t_heal, 1)
    res["dialled_across_the_cut"] = dialled
    agree = agreement_at_every_height(net)
    res["agreement_after_heal"] = agree
    for i in range(net.n):
        kept = still_in_chain(out["a"], lambda h, i=i: hash_at(net, i, h))
        if kept:
            raise Fail(f"blocks of the losing side are still in node {i}'s chain: {kept[:3]}")
    res["monerod"] = monero_summary(out["a"] + out["b"])
    say(f"  all {net.n} nodes are on B's tip {sb['hash'][:10]} at height {sb['height']}, {res['heal_to_convergence_s']} s after the bans were lifted"
        f"{' (after a manual dial)' if dialled else ''}; none of A's {a.blocks_a} blocks is in the chain")
    require_healthy(net)
    res["legacy_tips_after"] = require_legacy_unmoved(net)
    # the healed network keeps working
    rows = mine(net, ma, 3)
    if not rows:
        raise Fail(f"agc_miner at node {ma} printed no block after the heal")
    fin = require_single_tip(net, "after the heal", timeout=60, want=rows[-1]["hash"])
    res["after_heal"] = {"blocks": 3, "tip_height": fin["height"], "monerod": monero_summary(rows)}
    say(f"  3 more blocks mined at node {ma} after the heal reached everyone (height {fin['height']})")


# --------------------------------------------------------------------------------------------------------------
# restart (a real SIGKILL under load)
# --------------------------------------------------------------------------------------------------------------
KEPT_PROBLEM = re.compile(r"kept block store does not match[^\n]*")


@ends_on_liveness("restart", "after restart")
def cmd_restart(a: argparse.Namespace, net: A.Net, res: dict) -> None:
    """This leg's node stops are recorded, and liveness L4/L6 excuse a `sync.no_work_box` naming that node from the stop to 2 s after its new process starts."""
    victim = a.node if a.node is not None else net.n - 1
    if not 0 <= victim < net.n:
        raise Fail(f"--node {victim} is not a node of this {net.n}-node network")
    miner = 0 if victim != 0 else 1
    say(f"restart: SIGKILL node {victim} while node {victim} is being mined into; restart it; it must come back consistent and catch up")
    require_single_tip(net, "before the kill", timeout=60)
    log = Path(A.RUN) / "logs" / f"{net.nodes[victim]['window']}.pane.log"
    log_before = log.stat().st_size if log.exists() else 0

    box: dict = {}

    def burst() -> None:
        try:
            box["rows"] = mine(net, victim, a.burst, pause_ms=0, check=False)
        except Exception as e:  # noqa: BLE001
            box["err"] = e

    th = threading.Thread(target=burst)
    th.start()
    time.sleep(a.kill_after)
    pid = A.kill_node(net, victim)
    th.join()
    if "err" in box:
        raise Fail(f"the burst against node {victim} failed before the kill could be judged: {box['err']}")
    mined_at_victim = len(box.get("rows", []))
    if not 0 < mined_at_victim < a.burst:
        raise Fail(f"the kill did not land mid-burst: node {victim} had accepted {mined_at_victim} of {a.burst} blocks (adjust --kill-after / --burst)")
    say(f"  node {victim} (pid {pid}) killed after {mined_at_victim} of {a.burst} blocks were accepted by it")
    # the rest of the network goes on while it is down. First let the blocks the victim relayed before it died finish arriving: a miner
    # that asks for a template while the tip is still moving builds on a stale parent (Story 8.7 saw "cannot follow the tip" at 1195).
    require_single_tip(net, "the survivors after the kill", [i for i in range(net.n) if i != victim], timeout=60)
    rows = mine(net, miner, a.while_down)
    if not rows:
        raise Fail(f"agc_miner at node {miner} printed no block while node {victim} was down")
    res["killed"] = {"node": victim, "accepted_before_kill": mined_at_victim, "mined_while_down": len(rows),
                     "monerod": monero_summary(box.get("rows", []) + rows)}
    time.sleep(1)
    A.start_node(net, victim)
    t0 = time.monotonic()
    first = None
    while time.monotonic() - t0 < a.rejoin_timeout:
        first = agc_tip(net, victim)
        if first:
            break
        time.sleep(0.5)
    if not first:
        raise Fail(f"node {victim} did not answer with an AGC tip within {a.rejoin_timeout:.0f}s of its restart "
                   f"(it may have refused to start with a named error: tmux attach -r -t {net.session}:{net.nodes[victim]['window']})")
    res["restart"] = {"first_tip_after_restart": first, "seconds_to_answer": round(time.monotonic() - t0, 1)}
    say(f"  node {victim} answered {time.monotonic() - t0:.0f} s after the restart at height {first['height']} ({first['health']}); the network was at {rows[-1]['height']}")
    first = settled_health(net, victim)
    if first is None:
        raise Fail(f"node {victim} answered after its restart and then stopped answering while its health settled")
    res["restart"]["settled_tip_after_restart"] = first
    if first["health"] != "healthy":
        raise Fail(f"node {victim} restarted into a non-healthy state: {first['health']}")
    net_tip = rows[-1]
    # Either the victim is behind (it catches up) or, if the network had not yet taken some of the blocks it accepted before the kill, it
    # is AHEAD and, being heavier, the network takes ITS chain. Both are correct; what must hold is one tip, everywhere, and an
    # engine that is healthy. Record which it was.
    path = "victim behind: caught up" if first["height"] < net_tip["height"] else "victim ahead or level: the network reorganised onto it"
    fin = require_single_tip(net, "after the restart", timeout=a.rejoin_timeout)
    if fin["height"] < max(first["height"], net_tip["height"]):
        raise Fail(f"the network settled at {fin['height']}, below both the victim's {first['height']} and the miner's {net_tip['height']}")
    res["path"] = path
    res["settled_tip"] = {"height": fin["height"], "hash": fin["hash"]}
    res["caught_up_s"] = fin["seconds"]
    require_healthy(net)
    agree = agreement_at_every_height(net)
    res["agreement"] = agree
    text = log.read_bytes()[log_before:].decode(errors="replace") if log.exists() else ""
    problems = KEPT_PROBLEM.findall(text)
    res["kept_block_report_on_restart"] = problems or "clean (no mismatch reported)"
    say(f"  {path}; one tip at height {fin['height']} after {fin['seconds']} s; {agree['headers_compared']} hashes compared, all equal; "
        f"kept-block check on restart: {'; '.join(problems) if problems else 'clean'}")
    # and it is a full citizen again: it can serve and it can mine
    more = mine(net, victim, 2)
    if len(more) < 2:
        raise Fail(f"the restarted node {victim} mined only {len(more)} of 2 blocks")
    require_single_tip(net, "after the restarted node mined", timeout=60, want=more[-1]["hash"])
    res["after_restart_monerod"] = monero_summary(more)
    require_healthy(net)
    res["legacy_tips_after"] = require_legacy_unmoved(net)
    say(f"  the restarted node mined 2 blocks that reached every node")


KEPT_REFUSAL = re.compile(r"[^\n]*(?:kept block store does not match|does not hold block \d+ of its own chain)[^\n]*")
KEPT_ADOPTED = re.compile(r"[^\n]*adopted the staged \(write-ahead\) copies[^\n]*")
KEPT_HEALED = re.compile(r"[^\n]*the chain state was rewound to height[^\n]*")
# The node's own kill-point line, never the two error lines that also contain "FAILPOINT" (a bad spec, or not LocalNet: nothing armed).
FAILPOINT_FIRED = re.compile(r"FAILPOINT \w+: dying here on purpose")


@ends_on_liveness("restart")
def cmd_restart_failpoint(a: argparse.Namespace, net: A.Net, res: dict) -> None:
    """Story 2.10 (D-115, DW-304): the DETERMINISTIC kill. The victim is stopped, the network mines past it, and the victim is started with
    `AGC_FAILPOINT=<point>[:<nth>]` (a `--features failpoints` build, LocalNet only): it dies by itself at the Nth block it applies while
    catching up, exactly between the engine's commit and its kept-block promote. It is then restarted plainly. It must come back `healthy`,
    with NO refusal in its log (`kept block store does not match`, `does not hold block N of its own chain`), converge to one tip, and mine."""
    spec = a.failpoint
    if not spec:
        say("restart (failpoint): disabled (--failpoint '')")
        return
    victim = a.node if a.node is not None else net.n - 1
    miner = 0 if victim != 0 else 1
    say(f"restart (failpoint {spec}): node {victim} dies by itself at the kill point while catching up; restart it plainly; it must come back with no unservable height")
    require_single_tip(net, "before the failpoint run", timeout=60)
    log = Path(A.RUN) / "logs" / f"{net.nodes[victim]['window']}.pane.log"
    if not log.exists():
        raise Fail(f"node {victim}'s pane log {log} does not exist: the kill-point and refusal checks would pass vacuously")
    log_before = log.stat().st_size
    A.kill_node(net, victim)
    rows = mine(net, miner, a.while_down)
    if not rows:
        raise Fail(f"agc_miner at node {miner} printed no block while node {victim} was down")
    # The point fires at the Nth catch-up block: with fewer blocks behind, it can never fire, and the timeout below would blame the build.
    nth = int(spec.split(":", 1)[1]) if ":" in spec and spec.split(":", 1)[1].isdigit() else 1
    if len(rows) < nth:
        raise Fail(f"only {len(rows)} block(s) mined while node {victim} was down, fewer than the kill point's hit {nth}: raise --while-down")
    A.start_node(net, victim, env={"AGC_FAILPOINT": spec})
    t0 = time.monotonic()

    def log_text() -> str:
        return log.read_bytes()[log_before:].decode(errors="replace")

    # Poll from the start (no initial sleep): the node may fire the kill point and be gone before it is ever seen as an agc_node process.
    pid = None
    died = False
    while time.monotonic() - t0 < a.rejoin_timeout:
        fired_now = FAILPOINT_FIRED.search(log_text()) is not None
        if pid is None:
            try:
                cand = A.node_pid(net, victim)
                if Path(f"/proc/{cand}/comm").read_text().strip().startswith("agc_node"):
                    pid = cand
            except (Fail, OSError):
                pass
        if pid is not None and A._gone(pid):
            died = True
            break
        if pid is None and fired_now:
            time.sleep(0.5)                    # fired and already gone before it was seen: success once the log says so
            died = True
            break
        time.sleep(0.2)
    if not died:
        raise Fail(f"node {victim} did not die at the kill point within {a.rejoin_timeout:.0f}s: agc_node is probably built WITHOUT the "
                   f"failpoints feature. Build it with `cd node && cargo build --release -p agc_node --no-default-features --features "
                   f"failpoints --bins --examples`, or skip this run with `--failpoint ''`")
    time.sleep(0.5)                            # let the pane pipe flush the last line
    text = log_text()
    fired = FAILPOINT_FIRED.search(text) is not None
    if not fired:
        raise Fail(f"node {victim} died but its log has no FAILPOINT line: it did not die at the kill point {spec} (some other death). "
                   f"A build without `--features failpoints` never dies here; use `--failpoint ''` to skip this run")
    res["failpoint"] = {"spec": spec, "node": victim, "died_after_s": round(time.monotonic() - t0, 1), "fired_line_in_log": fired,
                        "mined_while_down": len(rows)}
    say(f"  node {victim} died {time.monotonic() - t0:.0f} s after its start, at the kill point (the FAILPOINT line is in its log)")
    time.sleep(1)
    log_mid = log.stat().st_size if log.exists() else 0
    A.start_node(net, victim)
    t1 = time.monotonic()
    first = None
    while time.monotonic() - t1 < a.rejoin_timeout:
        first = agc_tip(net, victim)
        if first:
            break
        time.sleep(0.5)
    if not first:
        raise Fail(f"node {victim} did not answer within {a.rejoin_timeout:.0f}s of its restart after the kill point")
    say(f"  node {victim} answered {time.monotonic() - t1:.0f} s after the restart at height {first['height']} ({first['health']})")
    first = settled_health(net, victim)
    if first is None:
        raise Fail(f"node {victim} answered after its restart after the kill point and then stopped answering while its health settled")
    res["failpoint"]["settled_tip_after_restart"] = first
    if first["health"] != "healthy":
        raise Fail(f"node {victim} restarted after the kill point into a non-healthy state: {first['health']}")
    fin = require_single_tip(net, "after the failpoint restart", timeout=a.rejoin_timeout)
    require_healthy(net)
    res["failpoint"]["settled_tip"] = {"height": fin["height"], "hash": fin["hash"]}
    res["failpoint"]["agreement"] = agreement_at_every_height(net)
    if not log.exists():
        raise Fail(f"node {victim}'s pane log {log} vanished: the refusal check would pass vacuously")
    after = log.read_bytes()[log_mid:].decode(errors="replace")
    refusals = KEPT_REFUSAL.findall(after)
    if refusals:
        raise Fail(f"node {victim} restarted after the kill point with an unservable height: {refusals[0][:300]}")
    res["failpoint"]["adopted_on_restart"] = [m[:300] for m in KEPT_ADOPTED.findall(after)] or "none (nothing needed adopting)"
    healed = KEPT_HEALED.findall(after)
    res["failpoint"]["healed_on_restart"] = [m[:300] for m in healed]
    if spec.split(":", 1)[0] == "after_engine_commit":
        # The kill lands after the engine's commit and before the promote, so the staged copy MUST be adopted; a heal by rewinding
        # instead would also come back healthy and would hide a broken adoption.
        if healed:
            raise Fail(f"node {victim} healed by REWINDING after an {spec} kill instead of adopting its staged block: {healed[0][:300]}")
        if isinstance(res["failpoint"]["adopted_on_restart"], str):
            raise Fail(f"node {victim} logged no adoption of its staged block after an {spec} kill: the write-ahead copy was not used")
    more = mine(net, victim, 2)
    if len(more) < 2:
        raise Fail(f"the restarted node {victim} mined only {len(more)} of 2 blocks")
    require_single_tip(net, "after the restarted node mined", timeout=60, want=more[-1]["hash"])
    require_healthy(net)
    say(f"  one tip at height {fin['height']}, no unservable height, {res['failpoint']['adopted_on_restart'] if isinstance(res['failpoint']['adopted_on_restart'], str) else 'staged block adopted'}; "
        f"the restarted node mined 2 blocks that reached every node")


# --------------------------------------------------------------------------------------------------------------
# payment (Story 3.3d): a real proof, ten nodes, a double spend on a second node, DW-271
# --------------------------------------------------------------------------------------------------------------
def pay(*args: str, timeout: int = 900) -> dict:
    """Run the wallet tool (examples/agc_pay) and return its one JSON line. A tool failure is a Fail carrying its stderr. `timeout` is in seconds."""
    if not PAY.exists():
        raise Fail(f"{PAY} is missing: build it (cd node && cargo build --release -p agc_node --bins --examples)")
    if args and args[0] == "award" and "--no-preflight" not in args:
        # Story 11.3: agc_pay's headroom preflight is a courtesy that refuses locally; this harness tests the NODE's refusal, so it opts out.
        args = (*args, "--no-preflight")
    try:
        r = subprocess.run([str(PAY), *args], capture_output=True, text=True, timeout=timeout)
    except subprocess.TimeoutExpired as e:
        raise Fail(f"agc_pay {args[0]} did not finish within {timeout}s") from e
    if r.returncode != 0:
        raise Fail(f"agc_pay {args[0]} failed: {r.stderr.strip()[-600:]}")
    rows = [line for line in r.stdout.splitlines() if line.startswith("{")]
    if not rows:
        raise Fail(f"agc_pay {args[0]} printed no JSON: {r.stdout[-300:]!r}")
    try:
        return json.loads(rows[-1])
    except json.JSONDecodeError as e:
        raise Fail(f"agc_pay {args[0]} printed a line that is not JSON: {rows[-1][:300]!r}") from e


def grpc_of(net: A.Net, i: int) -> str:
    return f"127.0.0.1:{net.nodes[i]['grpc']}"


def kept_blocks_of(net: A.Net, i: int) -> Path:
    return Path(net.nodes[i]["dir"]) / "localnet" / "data" / "base_node" / "agc_blocks"


def filler_target(last_fund: int, epoch_len: int = EPOCH_LEN, maturity: int = MATURITY) -> int:
    """The tip height at which a wallet funded at `last_fund` can pay with `owed > 0`: its coinbase has matured into the tree (`maturity`
    blocks later) AND the NEXT block opens an epoch after the one the coinbase was born in (a note of the same epoch owes nothing)."""
    return max(last_fund + maturity, (last_fund // epoch_len + 1) * epoch_len - 1)


def counters_on_all(net: A.Net, city: int) -> dict[int, int]:
    """Each node's `demurrage_in` for `city`, read over gRPC through the wallet's own transport."""
    with cf.ThreadPoolExecutor(max_workers=net.n) as ex:
        rows = list(ex.map(lambda i: pay("counter", "--city", str(city), "--node", grpc_of(net, i)), range(net.n)))
    return {i: int(r["demurrage_in"]) for i, r in enumerate(rows)}


def status_on_all(net: A.Net, payment: str) -> dict[int, dict]:
    with cf.ThreadPoolExecutor(max_workers=net.n) as ex:
        rows = list(ex.map(lambda i: pay("status", "--payment", payment, "--node", grpc_of(net, i)), range(net.n)))
    return dict(enumerate(rows))


def require_counters_moved(before: dict[int, int], after: dict[int, int], owed: int, what: str) -> None:
    """The city counter moved by EXACTLY `owed` on every node: not by the fee, not by the value, not on some nodes only."""
    if set(before) != set(after) or not before:
        raise Fail(f"{what}: counters were not read from the same nodes: {sorted(before)} vs {sorted(after)}")
    bad = {i: after[i] - before[i] for i in sorted(before) if after[i] - before[i] != owed}
    if bad:
        raise Fail(f"{what}: the city counter did not move by exactly owed={owed} on every node; it moved by {bad}")


def require_included_everywhere(statuses: dict[int, dict], height: int, spent_by: str, nodes: int) -> None:
    """Every one of `nodes` nodes says the nullifier is spent in the block at `height`, that the block is at or below its own tip, and who
    spent it (`spent_by`: 'this' for the payment that won, 'other' for the one that lost)."""
    if len(statuses) != nodes:
        raise Fail(f"{len(statuses)} nodes answered, not {nodes}")
    bad = {i: s for i, s in sorted(statuses.items())
           if not (s.get("state") == "included" and s.get("included_height") == height and s.get("tip_height", 0) >= height
                   and s.get("spent_by") == spent_by)}
    if bad:
        raise Fail(f"not every node reports the payment spent at height {height} by {spent_by!r}: {bad}")


def require_route_scan_agrees(scans: dict[int, dict], held: list[dict], want_skipped: bool = False) -> None:
    """Story 9.2 (D-131): every node's route (`GetAgcPublicNotes`), read by the wallet's own scan, must show the wallet exactly the coinbase
    notes the INDEPENDENT kept-block mirror (`agc_pay build`'s `held`) says it holds: the same leaves, the same node-derived amounts, the
    same commitments, on every node. Since Story 9.5 the routes also serve encrypted outputs, so the scan must NOT say it skipped them."""
    def key(n: dict) -> tuple:
        return (n["leaf_index"], int(n["amount"]), n["commitment"])
    want = sorted(key(n) for n in held)
    for i, s in sorted(scans.items()):
        got = sorted(key(n) for n in s["notes"])
        if got != want:
            raise Fail(f"node {i}'s route shows the wallet {got}, the kept blocks say it holds {want}")
        if s["found"] != len(want):
            raise Fail(f"node {i}: the scan reported {s['found']} notes found, expected {len(want)}")
        if s["encrypted_outputs_skipped"] is not want_skipped:
            raise Fail(f"node {i}: the scan's 'encrypted outputs skipped' is {s['encrypted_outputs_skipped']!r}, expected {want_skipped!r}: {s}")
        if s["rolled_back_to"] is not None:
            raise Fail(f"node {i}: the scan rolled back on a settled chain: {s}")


def require_found_payment(scans: dict[int, dict], commitment: str, amount: int, what: str, extra_notes: int = 0) -> None:
    """Story 9.5 (D-131): after the payment is mined, the recipient's OWN scan, through every node's routes, finds it: one new note of exactly
    `amount` whose commitment is the payment's, at the same leaf on every node, found through the encrypted passes (not skipped, no
    unspendable note). `extra_notes` is how many notes the wallet held before (the first scan's)."""
    leaves = set()
    for i, s in sorted(scans.items()):
        hits = [n for n in s["notes"] if n["commitment"] == commitment]
        if len(hits) != 1:
            raise Fail(f"{what}: node {i}'s scan found {len(hits)} notes with the payment's commitment {commitment[:12]}...: {s['notes']}")
        if int(hits[0]["amount"]) != amount:
            raise Fail(f"{what}: node {i} shows the payment as {hits[0]['amount']}, expected {amount}")
        if len(s["notes"]) != extra_notes + 1:
            raise Fail(f"{what}: node {i}'s wallet holds {len(s['notes'])} notes, expected {extra_notes + 1}: {s['notes']}")
        if s["encrypted_outputs_skipped"] is not False:
            raise Fail(f"{what}: node {i}'s scan skipped the encrypted outputs: {s}")
        if s["decrypt_attempts"] < 1 or s["outputs_seen"] < 2:
            raise Fail(f"{what}: node {i}'s scan did not run the encrypted passes (outputs seen {s['outputs_seen']}, decrypt attempts {s['decrypt_attempts']})")
        # Story 14.8 (D-234): `dropped` replaced the old `griefed` list. It counts view-tag survivors whose plaintext did not reproduce the commitment,
        # which includes the 1-in-256 false positives on OTHER wallets' outputs, so it is not required to be 0; what this leg requires is above (the
        # payment's own note found, exactly once, with its amount). A drop is only ever of a survivor whose decrypt was attempted.
        if not isinstance(s.get("dropped"), int) or not 0 <= s["dropped"] <= s["decrypt_attempts"]:
            raise Fail(f"{what}: node {i}'s scan reported dropped={s.get('dropped')!r} against {s['decrypt_attempts']} decrypt attempts")
        leaves.add(hits[0]["leaf_index"])
    if len(leaves) != 1:
        raise Fail(f"{what}: the nodes put the payment at different leaves: {sorted(leaves)}")


def require_refused_verbatim(result: dict, reason: str, what: str) -> None:
    """A second payment of a spent note must be REFUSED, with the node's own reason and nothing added."""
    if result.get("result") != "rejected":
        raise Fail(f"{what}: expected the node to refuse it, it said {result}")
    if result.get("reason") != reason:
        raise Fail(f"{what}: the refusal was {result.get('reason')!r}, expected the node's reason {reason!r} verbatim")


def require_confirmation(result: dict, want: str, spent: int, file_exists: bool, what: str) -> None:
    """`confirm`'s verdict, the wallet's spent-nullifier count, and whether the outbox file remains. DW-271: the loser is 'superseded'."""
    got = (result.get("confirmation"), result.get("spent_nullifiers"), result.get("file_exists"))
    if got != (want, spent, file_exists):
        raise Fail(f"{what}: confirm said {got}, expected {(want, spent, file_exists)}")


@ends_on_liveness("payment")
def cmd_payment(a: argparse.Namespace, net: A.Net, res: dict) -> None:
    if net.n < 2:
        raise Fail("payment needs at least two nodes (a double spend on a SECOND node)")
    first = a.miner
    second = (first + net.n // 2) % net.n
    say(f"payment: a real proof submitted to node {first}, mined there, asserted on all {net.n}; a double spend offered to node {second}")
    res["node_constants"] = require_node_constants()
    require_healthy(net)
    res["start"] = require_single_tip(net, "start", timeout=60)
    stamp = time.strftime("%Y%m%dT%H%M%S")
    wdir = A.RUN / "wallets" / f"story-3-3d-{stamp}"
    wa, wb = wdir / "a.agcw", wdir / "b.agcw"
    ka, kb = pay("new", "--wallet", str(wa)), pay("new", "--wallet", str(wb))
    res["wallets"] = {"a": {"pk": ka["pk"]}, "b": {"pk": kb["pk"]}}
    tag = "33" * 32

    # ---- fund A: blocks that pay A's note key, then enough more that the coinbase is in the tree and the next block opens a new epoch
    if a.fund < 1 or a.depth < 1:
        raise Fail("--fund and --depth must each be at least 1")
    fund = mine(net, first, a.fund, coinbase=(ka["pk"], tag))
    if len(fund) != a.fund:
        raise Fail(f"agc_miner printed {len(fund)} of {a.fund} funding blocks")
    last_fund = fund[-1]["height"]
    tip = agc_tip(net, first)
    if not tip:
        raise Fail(f"node {first} does not answer")
    want_tip = filler_target(last_fund)
    if want_tip > tip["height"]:
        mine(net, first, want_tip - tip["height"])
    tip = require_single_tip(net, "after funding", timeout=a.settle)
    if tip["height"] != want_tip:
        raise Fail(f"the network is at {tip['height']}, expected {want_tip} (something else is mining?)")
    say(f"  A funded by {a.fund} coinbases (blocks {fund[0]['height']}..{last_fund}); tip {tip['height']}: A's coinbases are matured and block {tip['height'] + 1} opens epoch {(tip['height'] + 1) // EPOCH_LEN}")
    res["funding"] = {"blocks": [r["height"] for r in fund], "tip": tip}

    city_before = counters_on_all(net, CITY)
    if len(set(city_before.values())) != 1:
        raise Fail(f"the nodes disagree about city {CITY}'s counter before the payment: {city_before}")
    res["city_counter_before"] = city_before[0]

    # ---- a REAL proof: two payments of the SAME note (the second is a double spend of the first)
    built = pay("build", "--wallet", str(wa), "--to-wallet", str(wb), "--amount", str(100 * 10**9), "--city", str(CITY),
                "--kept-blocks", str(kept_blocks_of(net, first)), "--tip-height", str(tip["height"]), "--tip-hash", tip["hash"],
                "--out-dir", str(wdir), "--count", "2")
    if len(built.get("payments", [])) != 2:
        raise Fail(f"agc_pay build was asked for 2 payments of one note and returned {len(built.get('payments', []))}")
    p0, p1 = built["payments"]
    if p0["nullifier"] != p1["nullifier"] or Path(p0["file"]).read_bytes() == Path(p1["file"]).read_bytes():
        raise Fail("the two payments must share a nullifier (one note) and differ in bytes (different randomness)")
    require_wire_bytes(p0["wire_bytes"], WIRE_ONE_INPUTS, "the one-input payment")
    require_wire_bytes(p1["wire_bytes"], WIRE_ONE_INPUTS, "its double spend")
    owed = int(p0["owed"])
    if owed <= 0:
        raise Fail(f"the payment owes nothing (owed {owed}): the funding did not age past an epoch boundary")
    if p0["epoch"] != (tip["height"] + 1) // EPOCH_LEN or p0["city"] != CITY:
        raise Fail(f"the wallet built for epoch {p0['epoch']} city {p0['city']}; expected {(tip['height'] + 1) // EPOCH_LEN} and {CITY}: this script's constants have drifted")
    res["payment"] = {"nullifier": p0["nullifier"], "owed": owed, "epoch": p0["epoch"], "city": p0["city"],
                      "wire_bytes": p0["wire_bytes"], "tree_root": built["tree_root"], "notes_held": built["notes_held"]}
    say(f"  a REAL proof built ({p0['wire_bytes']} B on the wire), nullifier {p0['nullifier'][:12]}..., owed {owed}; the wallet's tree matched every block's note_root")

    # ---- Story 9.2 (D-131): the same coinbase notes, found THROUGH THE ROUTE on every node by the wallet's own scan (a copy of A's wallet per node,
    # so each starts from nothing); the kept-block mirror above is the independent account they must equal. B, who mined nothing, finds none.
    scans: dict[int, dict] = {}
    for i in range(net.n):
        copy = wdir / f"a-route-node{i}.agcw"
        shutil.copyfile(wa, copy)
        scans[i] = pay("scan", "--wallet", str(copy), "--node", grpc_of(net, i))
    require_route_scan_agrees(scans, built["held"])
    other = pay("scan", "--wallet", str(wb), "--node", grpc_of(net, first))
    if other["found"] != 0 or other["notes"]:
        raise Fail(f"B mined nothing but the route showed B notes: {other}")
    res["route_scan"] = {"notes": [{k: n[k] for k in ("leaf_index", "amount")} for n in scans[0]["notes"]], "nodes": net.n,
                         "blocks_scanned": scans[0]["blocks_scanned"], "b_found": other["found"]}
    say(f"  GetAgcPublicNotes on all {net.n} nodes: A's wallet finds its {len(built['held'])} matured coinbases (leaf, amount, commitment equal to the kept-block mirror); B finds none")

    # ---- offer it to ONE node and mine it there
    sub = pay("submit", "--payment", p0["file"], "--node", grpc_of(net, first))
    if sub.get("result") != "accepted":
        raise Fail(f"node {first} did not accept a real payment: {sub}")
    pending = pay("status", "--payment", p0["file"], "--node", grpc_of(net, first))
    if pending["state"] != "pending":
        raise Fail(f"node {first} accepted the payment but reports it {pending}")
    elsewhere = pay("status", "--payment", p0["file"], "--node", grpc_of(net, second))
    res["before_mining"] = {"node": first, "state": pending["state"], f"node_{second}": elsewhere["state"]}
    # Story 16.31 (L2), the quiet window: nothing has mined since the submit, so every node that holds the payment now got it by relay.
    liveness_l2(net, "payment", [{"id": p0["file"], "admitted_by": first}])
    rows = mine(net, first, 1)
    if not rows or rows[0].get("degraded", True):
        raise Fail(f"the block that should carry the payment: {rows}")
    block = rows[0]
    res["block_bytes"] = require_block_bytes(block, 1, 0, "the block that carries the one-input payment", first_payments=first_payments_in(p0["wire_bytes"]))
    settle = require_single_tip(net, "after the payment's block", timeout=a.settle, want=block["hash"])
    st0 = status_on_all(net, p0["file"])
    require_included_everywhere(st0, block["height"], "this", net.n)
    hashes = {i: hash_at(net, i, block["height"]) for i in range(net.n)}
    if set(hashes.values()) != {block["hash"]}:
        raise Fail(f"the nodes hold different blocks at height {block['height']}: {hashes}")
    res["included"] = {"height": block["height"], "hash": block["hash"], "all_nodes_settled_s": settle["seconds"],
                       "status": {str(i): {k: s[k] for k in ("state", "included_height", "tip_height", "spent_by")} for i, s in st0.items()}}
    say(f"  mined at node {first} in block {block['height']}; all {net.n} nodes report the nullifier spent there, by THIS payment, one block hash")
    after = counters_on_all(net, CITY)
    require_counters_moved(city_before, after, owed, "after the payment")
    res["city_counter_after"] = after[0]
    say(f"  city {CITY}'s counter moved by exactly owed={owed} on all {net.n} nodes ({city_before[0]} -> {after[0]})")

    # ---- Story 9.5 (D-131): FIND MY PAYMENT. The recipient's own scan, through every node's routes (GetAgcEncryptedOutputs for pass 1,
    # GetAgcCiphertexts for pass 2), finds exactly the note A just sent, at the same leaf on every node; A's scan, run again from where it
    # stopped, finds A's change. B's wallet is a copy per node of the one scanned on the first node before the payment (so each node's scan
    # first reconciles those stored blocks against its own chain, then scans the new ones); A's is the copy each node's route scanned above.
    amount = 100 * 10**9
    b_scans: dict[int, dict] = {}
    a_scans: dict[int, dict] = {}
    for i in range(net.n):
        copy = wdir / f"b-route-node{i}.agcw"
        shutil.copyfile(wb, copy)
        b_scans[i] = pay("scan", "--wallet", str(copy), "--node", grpc_of(net, i))
        a_scans[i] = pay("scan", "--wallet", str(wdir / f"a-route-node{i}.agcw"), "--node", grpc_of(net, i))
    require_found_payment(b_scans, p0["recipient_commitment"], amount, "B's payment")
    require_found_payment(a_scans, p0["change_commitment"], int(p0["change_amount"]), "A's change", extra_notes=len(built["held"]))
    res["find_my_payment"] = {"nodes": net.n, "amount": amount, "leaf_index": b_scans[0]["notes"][0]["leaf_index"],
                              "b_decrypt_attempts": b_scans[0]["decrypt_attempts"], "b_outputs_seen": b_scans[0]["outputs_seen"],
                              "change_amount": int(p0["change_amount"])}
    say(f"  FIND MY PAYMENT on all {net.n} nodes: B's own scan (view tags, then ciphertexts) finds the 100-coin note at leaf {b_scans[0]['notes'][0]['leaf_index']}; A's finds its change")

    # ---- a double spend of the same note, offered to a SECOND node
    spent_before = pay("spent", "--wallet", str(wa))["spent_nullifiers"]
    dbl = pay("submit", "--payment", p1["file"], "--node", grpc_of(net, second))
    require_refused_verbatim(dbl, LOSER_REASON, f"the double spend offered to node {second}")
    again = pay("submit", "--payment", p0["file"], "--node", grpc_of(net, second))
    require_refused_verbatim(again, LOSER_REASON, f"the winning payment offered again to node {second}")
    spent_after, outbox_kept = pay("spent", "--wallet", str(wa))["spent_nullifiers"], Path(p1["file"]).exists()
    if spent_after != spent_before or not outbox_kept:
        raise Fail("a refused submit changed the wallet: it must record no spend and keep the outbox file")
    loser = pay("status", "--payment", p1["file"], "--node", grpc_of(net, second))
    if (loser["state"], loser["included_height"], loser["spent_by"]) != ("included", block["height"], "other"):
        raise Fail(f"asked about the LOSER, node {second} said {loser}: the note is spent at {block['height']} by another payment")
    require_counters_moved(city_before, counters_on_all(net, CITY), owed, "after the refused double spend")
    res["double_spend"] = {"node": second, "reason": dbl["reason"], "resubmitted_winner_reason": again["reason"], "loser_status": loser,
                           "wallet_spent_before": spent_before, "wallet_spent_after": spent_after, "outbox_kept": outbox_kept}
    say(f"  the double spend offered to node {second} was refused: {dbl['reason']!r}; the wallet recorded nothing; the counter did not move")

    # ---- DW-271: nothing is decided before the payment is deep; then the winner is `included` and the loser `superseded`
    early_w = pay("confirm", "--report-only", "--wallet", str(wa), "--payment", p0["file"], "--node", grpc_of(net, first), "--depth", str(a.depth))
    # Story 21.19: `agc_pay confirm` scans first, so the wallet has seen the coin spent in the tip block (1 recorded) and still moves no payment that shallow.
    require_confirmation(early_w, "not_yet", 1, True, "the winner, in the tip block")
    early_l = pay("confirm", "--report-only", "--wallet", str(wa), "--payment", p1["file"], "--node", grpc_of(net, second), "--depth", str(a.depth))
    require_confirmation(early_l, "not_yet", 1, True, "the loser, in the tip block")
    deeper = mine(net, first, a.depth)
    if len(deeper) != a.depth:
        raise Fail(f"agc_miner printed {len(deeper)} of {a.depth} blocks")
    require_single_tip(net, "after the confirmation depth", timeout=a.settle, want=deeper[-1]["hash"])
    win = pay("confirm", "--report-only", "--wallet", str(wa), "--payment", p0["file"], "--node", grpc_of(net, first), "--depth", str(a.depth))
    require_confirmation(win, "included", 1, False, "the winner, deep enough")
    lose = pay("confirm", "--report-only", "--wallet", str(wa), "--payment", p1["file"], "--node", grpc_of(net, second), "--depth", str(a.depth))
    require_confirmation(lose, "superseded", 1, False, "the payment that LOST (DW-271: never `included`)")
    res["confirm"] = {"depth": a.depth, "early": [early_w, early_l], "winner": win, "loser": lose}
    say(f"  at depth {a.depth}: the winner is `included`, the payment that lost is `superseded`; the wallet's scan recorded ONE spend for the one note")

    # ---- and nothing else moved
    require_counters_moved(city_before, counters_on_all(net, CITY), owed, "at the end")
    res["agreement"] = agreement_at_every_height(net)
    require_healthy(net)
    res["legacy_tips_after"] = require_legacy_unmoved(net)
    say(f"  all {net.n} nodes agree at every height 0..{res['agreement']['tip_height']}; every engine healthy; negative control: {legacy_verdict(res['legacy_tips_after'])}")
    say(f"  the block measures {res['block_bytes']['block_bytes']} B = header {res['block_bytes']['header_bytes']} + {BLOCK_COINBASE_BYTES} coinbase + {BLOCK_LIST_COUNTS} x {BLOCK_LIST_COUNT_BYTES} counts + 1 x {p0['wire_bytes']}")

    # ---- Story 14.9: the two-input shape (793 B, or 1,593 B with the trailer; its own circuit, its own list), on the same network
    payment_two_input_leg(a, net, res.setdefault("two_input", {}), first, second)


def payment_two_input_leg(a: argparse.Namespace, net: A.Net, res: dict, first: int, second: int) -> None:
    """Story 14.9 (D-234 section 3, D-813): a wallet holding two coinbases pays more than either covers, so the selection rule takes the TWO-input circuit: a 793 B payment
    (1,593 B when its flag is 1, as every first payment is) in its own list. It is accepted by one node, mined there, and on ALL nodes both of its `(city, owed)` tuples are credited (the counter moves by `owed_a + owed_b`),
    one block hash; its double spend is refused by a second node, and so is a ONE-input payment of one of its notes (one nullifier set spans both lists, I-11)."""
    say(f"payment (two-input): a fresh wallet with two coinbases pays more than either covers; 793 or 1,593 B, both tuples credited on all {net.n} nodes, doubles refused in either list")
    stamp = time.strftime("%Y%m%dT%H%M%S")
    wdir = A.RUN / "wallets" / f"story-14-9-{stamp}"
    wc, wd = wdir / "c.agcw", wdir / "d.agcw"
    kc, kd = pay("new", "--wallet", str(wc)), pay("new", "--wallet", str(wd))
    fund = mine(net, first, 2, coinbase=(kc["pk"], "44" * 32))
    if len(fund) != 2:
        raise Fail(f"agc_miner printed {len(fund)} of 2 funding blocks")
    last_fund = fund[-1]["height"]
    tip = agc_tip(net, first)
    if not tip:
        raise Fail(f"node {first} does not answer")
    want_tip = filler_target(last_fund)
    if want_tip > tip["height"]:
        mine(net, first, want_tip - tip["height"])
    tip = require_single_tip(net, "after the two-input funding", timeout=a.settle)
    if tip["height"] != want_tip:
        raise Fail(f"the network is at {tip['height']}, expected {want_tip} (something else is mining?)")
    city_before = counters_on_all(net, CITY)
    if len(set(city_before.values())) != 1:
        raise Fail(f"the nodes disagree about city {CITY}'s counter before the two-input payment: {city_before}")
    common = ["--wallet", str(wc), "--to-wallet", str(wd), "--city", str(CITY), "--kept-blocks", str(kept_blocks_of(net, first)),
              "--tip-height", str(tip["height"]), "--tip-hash", tip["hash"], "--out-dir", str(wdir)]
    built = pay("build", *common, "--amount", "1", "--count", "2", "--two-input")
    if len(built.get("payments", [])) != 2:
        raise Fail(f"agc_pay build --two-input returned {len(built.get('payments', []))} of 2 payments")
    t0, t1 = built["payments"]
    for what, t in (("the two-input payment", t0), ("its double spend", t1)):
        require_wire_bytes(t["wire_bytes"], WIRE_TWO_INPUTS, what)
    if (t0["nullifier_a"], t0["nullifier_b"]) != (t1["nullifier_a"], t1["nullifier_b"]) or Path(t0["file"]).read_bytes() == Path(t1["file"]).read_bytes():
        raise Fail("the two two-input payments must share their pair of nullifiers (one pair of notes) and differ in bytes (different randomness)")
    if t0["nullifier_a"] >= t0["nullifier_b"]:
        raise Fail("a two-input payment's nullifiers must be in strictly ascending order (D-813)")
    owed_a, owed_b = int(t0["owed_a"]), int(t0["owed_b"])
    if owed_a <= 0 or owed_b <= 0:
        raise Fail(f"a tuple owes nothing (owed {owed_a} and {owed_b}): the funding did not age past an epoch boundary")
    if (t0["city_a"], t0["city_b"]) != (CITY, CITY) or t0["epoch"] != (tip["height"] + 1) // EPOCH_LEN:
        raise Fail(f"the wallet built for cities {t0['city_a']},{t0['city_b']} epoch {t0['epoch']}; expected {CITY} and {(tip['height'] + 1) // EPOCH_LEN}")
    res["payment"] = {k: t0[k] for k in ("nullifier_a", "nullifier_b", "owed_a", "owed_b", "epoch", "wire_bytes", "amount")}
    sub = pay("submit", "--payment", t0["file"], "--node", grpc_of(net, first))
    if sub.get("result") != "accepted":
        raise Fail(f"node {first} did not accept a real two-input payment: {sub}")
    rows = mine(net, first, 1)
    if not rows or rows[0].get("degraded", True):
        raise Fail(f"the block that should carry the two-input payment: {rows}")
    block = rows[0]
    res["block_bytes"] = require_block_bytes(block, 0, 1, "the block that carries the two-input payment", first_payments=first_payments_in(t0["wire_bytes"]))
    settle = require_single_tip(net, "after the two-input payment's block", timeout=a.settle, want=block["hash"])
    hashes = {i: hash_at(net, i, block["height"]) for i in range(net.n)}
    if set(hashes.values()) != {block["hash"]}:
        raise Fail(f"the nodes hold different blocks at height {block['height']}: {hashes}")
    after = counters_on_all(net, CITY)
    require_counters_moved(city_before, after, owed_a + owed_b, "after the two-input payment (both tuples)")
    res["included"] = {"height": block["height"], "hash": block["hash"], "all_nodes_settled_s": settle["seconds"], "city_counter_before": city_before[0], "city_counter_after": after[0]}
    say(f"  {t0['wire_bytes']} B mined at node {first} in block {block['height']}; one block hash on all {net.n} nodes; city {CITY}'s counter moved by owed_a + owed_b = {owed_a} + {owed_b} on every node")
    # the doubles: the same pair again, the winner again, and a ONE-input payment of one of the same notes (the other list)
    dbl = pay("submit", "--payment", t1["file"], "--node", grpc_of(net, second))
    require_refused_verbatim(dbl, LOSER_REASON, f"the two-input double spend offered to node {second}")
    again = pay("submit", "--payment", t0["file"], "--node", grpc_of(net, second))
    require_refused_verbatim(again, LOSER_REASON, f"the winning two-input payment offered again to node {second}")
    cross = pay("build", *common, "--amount", str(100 * 10**9), "--count", "1")["payments"][0]
    require_wire_bytes(cross["wire_bytes"], WIRE_ONE_INPUTS, "the one-input payment of a note the two-input payment spent")
    if cross["nullifier"] not in (t0["nullifier_a"], t0["nullifier_b"]):
        raise Fail(f"the cross-list payment spends {cross['nullifier'][:12]}..., which is neither of the two-input payment's nullifiers: the test cannot show one set spans both lists")
    xs = pay("submit", "--payment", cross["file"], "--node", grpc_of(net, second))
    require_refused_verbatim(xs, LOSER_REASON, f"a one-input payment of a note a two-input payment spent, offered to node {second}")
    require_counters_moved(city_before, counters_on_all(net, CITY), owed_a + owed_b, "after the refused doubles")
    res["double_spend"] = {"node": second, "same_pair": dbl["reason"], "winner_again": again["reason"], "one_input_of_a_spent_note": xs["reason"]}
    res["agreement"] = agreement_at_every_height(net)
    require_healthy(net)
    say(f"  the doubles were refused with {LOSER_REASON!r} in both lists; all {net.n} nodes agree at every height 0..{res['agreement']['tip_height']}")


# --------------------------------------------------------------------------------------------------------------
# mechanism4 (Story 8.7): the Foundation on ten processes. AGREEMENT is the claim, never a rate (a 10-block epoch runs
# demurrage ~2,160x faster in wall clock) and never propagation (loopback). Nothing here adds an RPC, a field or a knob.
# --------------------------------------------------------------------------------------------------------------
COIN = 10**9
# docs/mechanisms.md section 2 is the ONLY place these are defined; the script quotes them as a cross-check of what the nodes serve
FOUNDATION_MINT = 3_000_000 * COIN
EPOCHS_PER_YEAR = 12
SPILL_CITIES = 300
ROSTER_LEN, = LV.need(K, "CITY_COUNT")
PERM_BIN = A.ROOT / "reference" / "phase1-math" / "city_permutation.bin"
CONSTANTS_RS = A.ROOT / "constants" / "src" / "lib.rs"
WRAP_EPOCH = ((ROSTER_LEN + SPILL_CITIES - 1) // SPILL_CITIES) - 1  # 94: positions 28,200..28,413 then 0..85, the first group that straddles 28,413
WRAP_START = WRAP_EPOCH * SPILL_CITIES                              # 28,200: the wrap group's first position
CITY_CHECK_EPOCHS = frozenset(range(1, 13)) | {WRAP_EPOCH - 1, WRAP_EPOCH, WRAP_EPOCH + 1}   # twelve consecutive spills (one year boundary inside), then the lap wrap
READ_WORKERS = 16
READ_PER_NODE = 6


class Settled:
    """The Foundation as an INDEPENDENT Python model has it once `epoch` is settled (mint if due, then decay 995/1000, then the equal
    split of the decay over 300 cities; the remainder stays). A cross-check of what the nodes serve, never a consensus path."""

    def __init__(self, epoch: int, balance: int, issuance: int, owed: int, each: int, cities: list[int]):
        self.epoch, self.balance, self.issuance, self.owed, self.each, self.cities = epoch, balance, issuance, owed, each, cities


def positions_for_epoch(epoch: int) -> list[int]:
    """The CIRCULAR walk (D-74): permutation positions (epoch*300 + i) mod 28,414, always exactly 300 of them."""
    start = ((epoch % ROSTER_LEN) * SPILL_CITIES) % ROSTER_LEN
    return [(start + i) % ROSTER_LEN for i in range(SPILL_CITIES)]


def load_permutation(path: Path = PERM_BIN) -> list[int]:
    """The frozen permutation (28,414 little-endian u16), refused unless it matches its committed sha256 and is a permutation."""
    import hashlib
    import struct
    raw = path.read_bytes()
    want = path.with_name(path.name + ".sha256").read_text().split()[0]
    if hashlib.sha256(raw).hexdigest() != want:
        raise Fail(f"{path} does not match its committed sha256")
    if len(raw) != 2 * ROSTER_LEN:
        raise Fail(f"{path} is {len(raw)} bytes, not {2 * ROSTER_LEN}")
    perm = list(struct.unpack(f"<{ROSTER_LEN}H", raw))
    if sorted(perm) != list(range(ROSTER_LEN)):
        raise Fail("the frozen permutation is not a permutation of the roster")
    return perm


def foundation_table(perm: list[int], last_epoch: int) -> list[Settled]:
    out: list[Settled] = []
    balance = issuance = 0
    for e in range(last_epoch + 1):
        if e % EPOCHS_PER_YEAR == 0:
            balance += FOUNDATION_MINT
            issuance += FOUNDATION_MINT
        owed = balance - balance * 995 // 1000
        each = owed // SPILL_CITIES
        balance -= each * SPILL_CITIES
        out.append(Settled(e, balance, issuance, owed, each, [perm[q] for q in positions_for_epoch(e)]))
    return out


def credit_epoch(credited: dict[int, int], s: Settled) -> None:
    if len(s.cities) != SPILL_CITIES or len(set(s.cities)) != SPILL_CITIES:
        raise Fail(f"epoch {s.epoch}: the walk selected {len(set(s.cities))} distinct cities of {len(s.cities)}, not exactly {SPILL_CITIES}")
    for c in s.cities:
        credited[c] = credited.get(c, 0) + s.each


def read_counters(net: A.Net, nodes: list[int], cities: list[int]) -> dict[int, dict[int, int]]:
    """node -> city -> demurrage_in, over gRPC through the wallet's own transport (GetAgcCityCounter; no new read exists, Story 8.7d)."""
    jobs = [(i, c) for c in cities for i in nodes]
    # A node answers at most 8 status/counter reads at once (RESOURCE_EXHAUSTED past it): hold each node to READ_PER_NODE.
    gates = {i: threading.Semaphore(READ_PER_NODE) for i in nodes}

    def one(ic: tuple[int, int]) -> int:
        i, c = ic
        with gates[i]:
            return int(pay("counter", "--city", str(c), "--node", grpc_of(net, i))["demurrage_in"])

    with cf.ThreadPoolExecutor(max_workers=min(READ_WORKERS, READ_PER_NODE * len(nodes))) as ex:
        vals = list(ex.map(one, jobs))
    out: dict[int, dict[int, int]] = {i: {} for i in nodes}
    for (i, c), v in zip(jobs, vals):
        out[i][c] = v
    return out


def require_counters_match(got: dict[int, dict[int, int]], expected: dict[int, int], what: str) -> None:
    """Every node's counter for every city in `expected` equals it EXACTLY: not once too many (a double credit), not once too few."""
    bad = [(i, c, v, expected[c]) for i, row in sorted(got.items()) for c, v in row.items() if v != expected[c]]
    if bad:
        raise Fail(f"{what}: {len(bad)} counter(s) differ from the model, e.g. (node, city, got, expected) {bad[:4]}")


def controls_for(perm: list[int], epoch: int, credited: dict[int, int], k: int = 6, exclude: frozenset[int] = frozenset()) -> list[int]:
    """Exactly `k` control cities outside the group(s) just checked (`exclude`, and epoch `epoch`'s own group): never-credited cities
    while any remain (expected 0), then, once the lap has credited every city, cities whose counter must still read EXACTLY the
    model's running total. The expected value of each is `credited.get(c, 0)`, so the negative control never silently disappears."""
    start = ((epoch % ROSTER_LEN) * SPILL_CITIES) % ROSTER_LEN
    group = {perm[(start + i) % ROSTER_LEN] for i in range(SPILL_CITIES)} | exclude
    walk = [perm[(start + SPILL_CITIES + j * 997) % ROSTER_LEN] for j in range(1, ROSTER_LEN)]
    out: list[int] = []
    for fresh in (True, False):
        for c in walk:
            if len(out) == k:
                return out
            if c not in group and c not in out and (c not in credited) == fresh:
                out.append(c)
    if len(out) != k:
        raise Fail(f"epoch {epoch}: only {len(out)} control cities outside the checked groups, not {k}")
    return out


def require_foundation_model(f: dict, s: Settled, signers: list[str] | None, what: str) -> None:
    """What a node serves equals the model for `s`: balance, cumulative issuance, no payments, and the same signer set throughout."""
    got = (f.get("balance"), f.get("cumulative_issuance"), f.get("paid"))
    if got != (str(s.balance), str(s.issuance), 0):
        raise Fail(f"{what}: (balance, issuance, paid) = {got}, the model says {(str(s.balance), str(s.issuance), 0)} for epoch {s.epoch}")
    if signers is not None and f.get("signers") != signers:
        raise Fail(f"{what}: the signer set changed: {f.get('signers')} (genesis {signers})")


def require_epoch_constants() -> None:
    """The epoch is shortened by CONFIGURATION ONLY: the consensus constants are read, never changed, and the script's own number is checked
    against the localnet one. (The live proof is that the nodes' balances match the model at epoch = height // 10.)"""
    require_node_constants()
    text = CONSTANTS_RS.read_text()
    vals = {k: int(m.group(1).replace("_", "")) for k, m in
            ((k, re.search(rf"pub const {k}: u64 = ([0-9_]+);", text)) for k in
             ("AGC_BLOCKS_PER_EPOCH_MAINNET", "AGC_BLOCKS_PER_EPOCH_TESTNET", "AGC_BLOCKS_PER_EPOCH_LOCALNET")) if m}
    if vals.get("AGC_BLOCKS_PER_EPOCH_MAINNET") != 43_200:
        raise Fail(f"the mainnet epoch constant is {vals.get('AGC_BLOCKS_PER_EPOCH_MAINNET')}, not 43,200 (Story 1.25; 21,600 at 120 s): it must not change")
    if vals.get("AGC_BLOCKS_PER_EPOCH_TESTNET") != 1_440:
        raise Fail(f"the testnet epoch constant is {vals.get('AGC_BLOCKS_PER_EPOCH_TESTNET')}, not 1,440 (Story 1.25; 720 at 120 s)")
    if vals.get("AGC_BLOCKS_PER_EPOCH_LOCALNET") != EPOCH_LEN:
        raise Fail(f"agc_live.py assumes a {EPOCH_LEN}-block localnet epoch, the constant is {vals.get('AGC_BLOCKS_PER_EPOCH_LOCALNET')}")
    m = re.search(r"pub const AGC_FIRST_RELEASE_DEPTH_LOCALNET: u64 = ([0-9_]+);", text)
    if not m or int(m.group(1)) != FIRST_RELEASE_DEPTH_LOCALNET:
        raise Fail(f"agc_live.py waits {FIRST_RELEASE_DEPTH_LOCALNET} blocks before a first release; the localnet constant is {m.group(1) if m else 'missing'}")
    r = subprocess.run(["git", "-C", str(A.ROOT), "status", "--porcelain", "--", "constants/src/lib.rs"], capture_output=True, text=True)
    if r.returncode != 0:
        raise Fail(f"cannot check constants/src/lib.rs for uncommitted edits: git status failed ({r.stderr.strip()})")
    if r.stdout.strip():
        raise Fail(f"constants/src/lib.rs has uncommitted changes ({r.stdout.strip()}): a run may not shorten an epoch by editing the constant")


def settled_everywhere(net: A.Net, height: int, want: str | None = None) -> dict:
    """One tip (the hash `want`, if given) at `height` on all ten nodes, and byte-identical Foundation state on all ten (equal digests)."""
    tip = require_single_tip(net, f"height {height}", timeout=60, want=want)
    if tip["height"] != height:
        raise Fail(f"the network is at {tip['height']}, expected {height} (something else is mining?)")
    return require_foundation_agreement(net, height) | {"hash": tip["hash"]}


def verify_tail(net: A.Net, table: list[Settled], perm: list[int], credited: dict[int, int], done_epoch: int, signers: list[str], what: str) -> dict:
    """After a leg that moved the tip by its own means (a heal, a restart): every node holds the model's state at the tip, and the counters of
    every epoch settled since `done_epoch` are EXACTLY the model's on all ten (no double credit after a reorg or a replay)."""
    tip = require_single_tip(net, what, timeout=120)
    h = tip["height"]
    top = h // EPOCH_LEN
    if top >= len(table):
        raise Fail(f"{what}: the tip {h} is beyond the model's table (epoch {top})")
    if top <= done_epoch:
        raise Fail(f"{what}: the tip {h} (epoch {top}) settled no epoch after {done_epoch}: there is no new spill to check")
    f = require_foundation_agreement(net, h)
    require_foundation_model(f, table[top], signers, what)
    for s in table[done_epoch + 1: top + 1]:
        credit_epoch(credited, s)
    touched = sorted({c for s in table[done_epoch + 1: top + 1] for c in s.cities})
    ctl = controls_for(perm, top, credited, exclude=frozenset(touched))
    got = read_counters(net, list(range(net.n)), touched + ctl)
    require_counters_match(got, {c: credited.get(c, 0) for c in touched + ctl}, what)
    return {"tip": tip, "epochs_checked": [done_epoch + 1, top], "cities_read_per_node": len(touched) + len(ctl), "controls": len(ctl), "digest": f["digest"]}


@ends_on_liveness("mechanism4")
def cmd_mechanism4(a: argparse.Namespace, net: A.Net, res: dict) -> None:
    legs = {x.strip() for x in a.legs.split(",") if x.strip()}
    if not legs:
        raise Fail("--legs selects no leg: refusing a vacuous PASS")
    unknown = legs - {"walk", "partition", "restart"}
    if unknown:
        raise Fail(f"unknown --legs {sorted(unknown)} (walk, partition, restart)")
    if a.last_epoch < 0:
        raise Fail(f"--last-epoch {a.last_epoch}: must be >= 0")
    if a.last_epoch < WRAP_EPOCH + 2 and "walk" in legs:
        raise Fail(f"--last-epoch must be at least {WRAP_EPOCH + 2} to cover the lap wrap")
    miner = a.miner
    say(f"mechanism4: Foundation on {net.n} nodes, epoch {EPOCH_LEN} blocks by configuration, legs {sorted(legs)}; AGREEMENT only, never a rate or propagation")
    require_epoch_constants()
    res["epoch_constant_unchanged"] = {"mainnet": 43_200, "testnet": 1_440, "localnet": EPOCH_LEN}
    perm = load_permutation()
    table = foundation_table(perm, a.last_epoch + 100)
    res["permutation_checked"] = True
    require_healthy(net)
    tip = require_single_tip(net, "start", timeout=60)
    h = tip["height"]
    e0 = h // EPOCH_LEN
    if e0 >= len(table):
        raise Fail(f"the network is at epoch {e0}, beyond the model's table ({len(table)} epochs): raise --last-epoch")
    if "walk" in legs and h != 0:
        raise Fail(f"the walk leg checks genesis, the first twelve spills and a year boundary: it needs a FRESH network at height 0, not {h}")
    # ---- genesis / start: identical Foundation state, the signer set and the model's balance on all ten
    f = settled_everywhere(net, h, tip["hash"])
    require_foundation_model(f, table[e0], None, "start")
    signers = f["signers"]
    if not signers or not 1 <= f.get("threshold", 0) <= len(signers) or len(set(signers)) != len(signers):
        raise Fail(f"the signer set is not well formed: {signers} threshold {f.get('threshold')}")
    res["start"] = {"height": h, "digest": f["digest"], "balance": f["balance"], "cumulative_issuance": f["cumulative_issuance"],
                    "signers": signers, "threshold": f["threshold"]}
    say(f"  start at height {h}: all {net.n} nodes hold balance {f['balance']}, issuance {f['cumulative_issuance']}, {len(signers)} signer(s), digest {f['digest'][:12]}")
    credited: dict[int, int] = {}
    for s in table[: e0 + 1]:
        credit_epoch(credited, s)
    done = e0

    if "walk" in legs:
        done = _walk(a, net, res, perm, table, credited, signers, miner, done)
    if "partition" in legs:
        done = _partition_leg(a, net, res, perm, table, credited, signers, miner, done)
    if "restart" in legs:
        done = _restart_leg(a, net, res, perm, table, credited, signers, miner, done)
    res["agreement"] = agreement_at_every_height(net)
    require_healthy(net)
    res["legacy_tips_after"] = require_legacy_unmoved(net)
    res["deferred"] = {"payment_with_a_purpose": "Story 8.7d (D-107): a Foundation payment has no carrier in a block",
                       "spill_selection_read": "no node read says WHICH cities a spill selected: the 300 cities are the model's, and their credits are read per city through GetAgcCityCounter"}
    say(f"  all {net.n} nodes agree at every height 0..{res['agreement']['tip_height']}; every engine healthy; negative control: {legacy_verdict(res['legacy_tips_after'])}")


def _walk(a, net, res, perm, table, credited, signers, miner, done) -> int:
    out = res.setdefault("walk", {"year_boundaries": [], "spills": [], "wrap": None})
    tip = require_single_tip(net, "walk start", timeout=60)
    all_nodes = list(range(net.n))
    for e in range(done + 1, a.last_epoch + 1):
        hb = EPOCH_LEN * e
        need = hb - 1 - tip["height"]
        if need < 0:
            raise Fail(f"the network is already at {tip['height']}, past the block before epoch {e}'s boundary")
        if need:
            rows = mine(net, miner, need)
            if len(rows) != need:
                raise Fail(f"agc_miner printed {len(rows)} of {need} blocks")
            tip = require_single_tip(net, f"before epoch {e}", timeout=a.settle, want=rows[-1]["hash"])
        before = settled_everywhere(net, hb - 1, tip["hash"])
        require_foundation_model(before, table[e - 1], signers, f"before epoch {e}")
        rows = mine(net, miner, 1)
        if len(rows) != 1:
            raise Fail(f"agc_miner printed no boundary block for epoch {e}")
        tip = require_single_tip(net, f"epoch {e} boundary", timeout=a.settle, want=rows[0]["hash"])
        after = settled_everywhere(net, hb, tip["hash"])
        require_foundation_model(after, table[e], signers, f"epoch {e} boundary")
        jump = int(after["cumulative_issuance"]) - int(before["cumulative_issuance"])
        want_jump = FOUNDATION_MINT if e % EPOCHS_PER_YEAR == 0 else 0
        if jump != want_jump:
            raise Fail(f"epoch {e}: cumulative issuance moved by {jump}, expected {want_jump}")
        credit_epoch(credited, table[e])
        if e % EPOCHS_PER_YEAR == 0:
            out["year_boundaries"].append({"epoch": e, "height": hb, "block": tip["hash"], "issuance_jump": jump, "digest": after["digest"],
                                           "nodes_identical": net.n})
            say(f"  year boundary, epoch {e}, height {hb}: +{jump // COIN:,} AGC on all {net.n} nodes in block {tip['hash'][:10]}, one digest")
        if e in CITY_CHECK_EPOCHS:
            s = table[e]
            ctl = controls_for(perm, e, credited)
            got = read_counters(net, all_nodes, s.cities + ctl)
            require_counters_match(got, {c: credited.get(c, 0) for c in s.cities + ctl}, f"epoch {e}'s spill")
            out["spills"].append({"epoch": e, "height": hb, "distinct_cities": len(set(s.cities)), "each": s.each, "nodes_identical": net.n,
                                  "cities_read_per_node": len(s.cities) + len(ctl), "controls": len(ctl)})
            say(f"  epoch {e} spill: {len(set(s.cities))} distinct cities, {s.each} each, on all {net.n} nodes; digest {after['digest'][:12]}")
            if e == WRAP_EPOCH:
                out["wrap"] = _wrap(a, net, perm, table, credited, e)
        else:
            out.setdefault("boundaries_checked_by_digest", []).append(e)
        done = e
    if out["wrap"] is None:
        raise Fail(f"the walk ended at epoch {done} without the lap wrap at epoch {WRAP_EPOCH}: that row was never checked")
    return done


def _wrap(a, net, perm, table, credited, e) -> dict:
    """The LAP WRAP: epoch 94's group straddles position 28,413. Still exactly 300 cities, never a short group, and (read off the nodes) EVERY
    roster city has been credited as many times as the model says across the lap: once, but twice for the cities at the positions the wrap group
    re-enters (0..85 for the 28,414-city roster)."""
    pos = positions_for_epoch(e)
    if pos != list(range(WRAP_START, ROSTER_LEN)) + list(range(0, SPILL_CITIES - (ROSTER_LEN - WRAP_START))) or len(set(pos)) != SPILL_CITIES:
        raise Fail(f"epoch {e}'s group is not the straddling walk of exactly 300 positions: {pos[:3]}..{pos[-3:]}")
    if len(credited) != ROSTER_LEN:
        raise Fail(f"after epoch {e} the model has credited {len(credited)} cities, not all {ROSTER_LEN}")
    if not 1 <= a.lap_nodes <= net.n:
        raise Fail(f"--lap-nodes {a.lap_nodes}: must be 1..{net.n}")
    nodes = list(dict.fromkeys([0, net.n - 1] + list(range(1, net.n - 1))))[: a.lap_nodes]
    allc = list(range(ROSTER_LEN))
    t0 = time.monotonic()
    # Story 17.2 (DW-981): the whole roster is read through the PAGED route (`agc_pay counters`, 1,000 cities a page: `all_city_counters`), not one
    # `agc_pay counter --city N` per city per node (about 9 a second, about 25 minutes a sweep, which put the leg at about 91 minutes against the tier's cap).
    got = {i: {c: v[0] for c, v in row.items()} for i, row in all_city_counters(net, nodes).items()}
    require_counters_match(got, {c: credited.get(c, 0) for c in allc}, f"the full lap after epoch {e}")
    times = {c: 0 for c in allc}
    for t in table[: e + 1]:
        for c in t.cities:
            times[c] += 1
    twice = sum(1 for n in times.values() if n == 2)
    second_lap = {perm[q] for q in range(SPILL_CITIES - (ROSTER_LEN - WRAP_START))}
    if any(n not in (1, 2) for n in times.values()) or {c for c, n in times.items() if n == 2} != second_lap:
        raise Fail(f"across the lap every city must be credited once, and exactly {len(second_lap)} twice: got {sorted(set(times.values()))}, {twice} twice")
    res_wrap = {"epoch": e, "positions": f"{pos[0]}..{ROSTER_LEN - 1} then 0..{pos[-1]}", "group_size": len(pos), "distinct": len(set(pos)),
                "roster_cities_read": len(allc), "nodes_read_in_full": nodes, "seconds": round(time.monotonic() - t0, 1),
                "every_city_credited_at_least_once": True, "cities_credited_twice": twice}
    say(f"  LAP WRAP at epoch {e}: a group of {len(pos)} distinct cities straddling position {ROSTER_LEN - 1}; all {ROSTER_LEN} roster counters read on node(s) {nodes} equal the model (every city credited as often as the lap says)")
    return res_wrap


def _partition_leg(a, net, res, perm, table, credited, signers, miner, done) -> int:
    out = res.setdefault("partition_across_boundary", {})
    tip = require_single_tip(net, "before the partition leg", timeout=60)
    need = (EPOCH_LEN - 3 - tip["height"] % EPOCH_LEN) % EPOCH_LEN       # fork at height % 10 == 7: both halves cross the next boundary
    if need:
        rows = mine(net, miner, need)
        if len(rows) != need:
            raise Fail(f"agc_miner printed {len(rows)} of {need} blocks")
        tip = require_single_tip(net, "positioning", timeout=a.settle, want=rows[-1]["hash"])
    fork = tip["height"]
    if fork % EPOCH_LEN != EPOCH_LEN - 3 or a.part_a < 4 or a.part_b <= a.part_a:
        raise Fail(f"fork {fork}: need height % {EPOCH_LEN} == {EPOCH_LEN - 3}, --part-a >= 4 and --part-b > --part-a")
    boundary = fork + 3
    boundary_epoch = boundary // EPOCH_LEN

    def look(net_, half_a, half_b, sa, sb, r):
        fa = require_foundation_agreement(net_, sa["height"], half_a)
        fb = require_foundation_agreement(net_, sb["height"], half_b)
        for f, s in ((fa, sa), (fb, sb)):
            require_foundation_model(f, table[s["height"] // EPOCH_LEN], signers, "a half before the heal")
        if fa["digest"] == fb["digest"]:
            raise Fail("the two halves hold the same Foundation digest at different heights: the digest is not reading the tip")
        r["foundation_before_heal"] = {"a": {"height": sa["height"], "epoch": sa["height"] // EPOCH_LEN, "digest": fa["digest"]},
                                       "b": {"height": sb["height"], "epoch": sb["height"] // EPOCH_LEN, "digest": fb["digest"]}}
        say(f"  before the heal: half A (height {sa['height']}) and half B ({sb['height']}) have each applied epoch {boundary_epoch}'s spill on their own chain")

    if (fork + a.part_a) < boundary or (fork + a.part_b) < boundary:
        raise Fail("both halves must cross the boundary")
    b = argparse.Namespace(**{**vars(a), "blocks_a": a.part_a, "blocks_b": a.part_b, "on_diverged": look})
    say(f"mechanism4 partition: fork at {fork}, boundary {boundary} (epoch {boundary_epoch}) inside BOTH sides: A mines {a.part_a}, B mines {a.part_b}")
    cmd_partition_heal(b, net, out)
    if "foundation_before_heal" not in out:
        raise Fail("the before-the-heal look never ran: each half's spill went unchecked")
    out["fork_height"], out["boundary"] = fork, boundary
    out["after"] = verify_tail(net, table, perm, credited, done, signers, "after the heal across a boundary")
    say(f"  healed: one tip at {out['after']['tip']['height']}; Foundation identical on all {net.n} and equal to the model; epochs {out['after']['epochs_checked']} credited exactly once on every node")
    return out["after"]["tip"]["height"] // EPOCH_LEN


def _restart_leg(a, net, res, perm, table, credited, signers, miner, done) -> int:
    out = res.setdefault("restart_mid_epoch", {})
    victim = a.node if a.node is not None else net.n - 1
    if not 0 <= victim < net.n:
        raise Fail(f"--node {victim} is not a node")
    log = Path(A.RUN) / "logs" / f"{net.nodes[victim]['window']}.pane.log"
    if not log.exists():
        raise Fail(f"node {victim}'s pane log {log} does not exist: the alignment scan would check nothing")
    log_before = log.stat().st_size                                      # once: every attempt's restart is scanned
    for attempt in range(1, 4):
        tip = require_single_tip(net, "before the restart leg", timeout=60)
        need = (EPOCH_LEN + 3 - tip["height"] % EPOCH_LEN) % EPOCH_LEN
        if need:
            rows = mine(net, miner if miner != victim else (victim + 1) % net.n, need)
            if len(rows) != need:
                raise Fail(f"agc_miner printed {len(rows)} of {need} blocks")
            require_single_tip(net, "positioning", timeout=a.settle, want=rows[-1]["hash"])
        r: dict = {}
        cmd_restart(a, net, r)
        first = r["restart"]["first_tip_after_restart"]["height"]
        out = res["restart_mid_epoch"] = r | {"attempt": attempt}
        if first % EPOCH_LEN != 0:
            break
        say(f"  attempt {attempt}: the node came back exactly on a boundary (height {first}); trying again so the restart lands mid-epoch")
    else:
        raise Fail("three restarts all came back on an epoch boundary: no mid-epoch restart was observed")
    if not log.exists() or log.stat().st_size <= log_before:
        raise Fail(f"node {victim}'s pane log is missing or did not grow across the restart: the alignment scan would check nothing")
    text = log.read_bytes()[log_before:].decode(errors="replace")
    bad = re.findall(r"[^\n]*(?:NotAligned|not aligned|misaligned)[^\n]*", text, flags=re.I)
    if bad:
        raise Fail(f"node {victim}'s log reports an alignment failure on restart: {bad[0][:300]}")
    out["alignment_failures_in_log"] = 0
    out["after"] = verify_tail(net, table, perm, credited, done, signers, "after the restart")
    say(f"  node {victim} restarted at height {first} (mid-epoch), reopened aligned (all eight engines, the Foundation the eighth) and holds the model's state; epochs {out['after']['epochs_checked']} credited exactly once on all {net.n} nodes")
    return out["after"]["tip"]["height"] // EPOCH_LEN


# --------------------------------------------------------------------------------------------------------------
# mechanism3 (Story 9.4): an award, its stages, a released note SPENT, a cancellation, on ten processes. AGREEMENT is the claim:
# never a rate (a 10-block epoch) and never propagation (loopback). The items are built and signed by `agc_pay` under the LocalNet
# city key (Story 9.3, its secrets are PUBLISHED); the node adds no RPC and no field for this leg. ⛔ Nothing here clears I-9.
# --------------------------------------------------------------------------------------------------------------
AWARD_CITY = 11                  # the city that awards (its LocalNet key signs); CITY (7) takes the released note's demurrage
AWARD_TOTAL = 10 * COIN          # D-209: no cap floor, so a Z5 city's epoch-1 cap is 33.33 AGC; two awards of 10 fit
AWARD_SCHEDULE = "2500,5000,10000"           # three releases: 2.5, 2.5 and 5 AGC of 10
AWARD_TRANCHES = [5 * COIN // 2, 5 * COIN // 2, 5 * COIN]
# Story 9.12: blocks a first release waits after its sync on LocalNet. ONE copy in code: `agc_constants::AGC_FIRST_RELEASE_DEPTH_LOCALNET`
# (constants/src/lib.rs); the node refuses a first release sooner, so a drift fails this leg loudly.
FIRST_RELEASE_DEPTH_LOCALNET, = LV.need(K, "AGC_FIRST_RELEASE_DEPTH")
AWARD_EXPIRY_EPOCHS = 5          # registration epoch + 5: inside mechanisms.md's maximum (6)
SPEND_AMOUNT = 1 * COIN         # what the payee sends on from a released note
FEE_BOUND = COIN                 # an item's fee is a per-byte price on ~300 B: far under 1 AGC, so a move of `tranche + FEE_BOUND` is a bug


def blocks_to_epoch_start(tip_height: int, min_epoch: int = 1, epoch_len: int = EPOCH_LEN) -> int:
    """Blocks to mine so that the NEXT block is the first of an epoch, and that epoch is at least `min_epoch`."""
    nxt = max(min_epoch * epoch_len, -(-(tip_height + 1) // epoch_len) * epoch_len)
    return nxt - 1 - tip_height


def awards_on_all(net: A.Net, nodes: list[int] | None = None) -> dict[int, dict | None]:
    """Each node's award table read (`GET /get_agc_awards`: counts and a digest of the public fields), or None where it does not answer."""
    nodes = list(range(net.n)) if nodes is None else nodes

    def one(i: int) -> dict | None:
        try:
            return A.http_get_agc(net.nodes[i]["http"] + "/get_agc_awards", timeout=5)
        except (urllib.error.URLError, OSError, ValueError, http.client.HTTPException):
            return None

    with cf.ThreadPoolExecutor(max_workers=max(1, len(nodes))) as ex:
        return dict(zip(nodes, ex.map(one, nodes)))


def require_awards_agree(reads: dict[int, dict | None], height: int | None, what: str) -> dict:
    """Every node answered an award-table read, at `height` if given (with a tip), and all say the SAME counts and the same digest.
    Raises Fail naming the odd node out; a malformed body is a Fail, never a KeyError."""
    if not reads:
        raise Fail(f"{what}: no nodes to compare")
    silent = sorted(i for i, r in reads.items() if r is None)
    if silent:
        raise Fail(f"{what}: nodes {silent} did not answer an award-table read")
    keys = ("live", "settled", "tombstones", "releases_made")
    bad = sorted(i for i, r in reads.items()
                 if not isinstance(r, dict) or r.get("has_tip") is not True or type(r.get("tip_height")) is not int
                 or not isinstance(r.get("digest"), str) or not r["digest"] or any(type(r.get(k)) is not int for k in keys))
    if bad:
        raise Fail(f"{what}: nodes {bad} answered an award-table read with no tip, no digest or a malformed count")
    if height is not None:
        off = {i: r["tip_height"] for i, r in reads.items() if r["tip_height"] != height}
        if off:
            raise Fail(f"{what}: award-table reads not at height {height}: {off}")
    if len({r["tip_height"] for r in reads.values()}) != 1:
        raise Fail(f"{what}: award-table reads at different heights: {({i: r['tip_height'] for i, r in sorted(reads.items())})}")
    views = {i: tuple(r[k] for k in keys) + (r["digest"],) for i, r in reads.items()}
    if len(set(views.values())) != 1:
        raise Fail(f"{what}: the award tables differ: " + str({i: (v[:4], v[4][:8]) for i, v in sorted(views.items())}))
    return next(iter(reads.values()))


def require_award_shape(t: dict, what: str, live: int | None = None, releases: int | None = None, rows: int | None = None) -> None:
    """The counts an award table must show: `live` live awards, `releases` releases made, and `rows` = live + settled + tombstones (every
    award registered is in exactly one of the three: lazy expiry moves a row, never loses one)."""
    got = (t["live"], t["releases_made"], t["live"] + t["settled"] + t["tombstones"])
    for name, want, g in (("live", live, got[0]), ("releases_made", releases, got[1]), ("rows", rows, got[2])):
        if want is not None and g != want:
            raise Fail(f"{what}: the award table shows {name}={g}, expected {want}: {t}")


def city_accounts(net: A.Net, city: int) -> dict[int, tuple[int, int]]:
    """Each node's `(demurrage_in, outflow)` for `city`, read over gRPC through the wallet's own transport."""
    with cf.ThreadPoolExecutor(max_workers=net.n) as ex:
        rows = list(ex.map(lambda i: pay("counter", "--city", str(city), "--node", grpc_of(net, i)), range(net.n)))
    return {i: (int(r["demurrage_in"]), int(r["outflow"])) for i, r in enumerate(rows)}


def require_city_account_agrees(accts: dict[int, tuple[int, int]], what: str) -> tuple[int, int]:
    if not accts:
        raise Fail(f"{what}: no counters were read")
    if len(set(accts.values())) != 1:
        raise Fail(f"{what}: the nodes disagree about the city's (demurrage_in, outflow): {dict(sorted(accts.items()))}")
    return next(iter(accts.values()))


def require_outflow_moved(before: tuple[int, int], after: tuple[int, int], paid: int, what: str) -> int:
    """A release's tranche is the city's OUTFLOW (and its item fee also draws on the treasury): `outflow` rose by at least `paid` and by
    `paid` plus less than FEE_BOUND (a per-byte fee), and the demurrage side did not move. Returns the fee part."""
    d_out = after[1] - before[1]
    if after[0] != before[0]:
        raise Fail(f"{what}: demurrage_in moved ({before[0]} -> {after[0]}), a release and its fee are outflow")
    if not paid <= d_out < paid + FEE_BOUND:
        raise Fail(f"{what}: outflow moved by {d_out}, expected {paid} plus a fee under {FEE_BOUND}")
    return d_out - paid


def item_accepted(r: dict, what: str) -> dict:
    """An item the wallet tool offered must be ACCEPTED by the node's item lane; its refusal comes back verbatim in the failure."""
    if r.get("result") != "accepted":
        raise Fail(f"{what}: the node did not accept the item: {r.get('code')} {r.get('reason') or r}")
    return r


def mine_item_block(net: A.Net, node: int, settle: float, what: str) -> dict:
    """Mine ONE block at `node` (whose item lane holds what was offered), wait for one tip on all ten, and return the row."""
    rows = mine(net, node, 1)
    if len(rows) != 1 or rows[0].get("degraded", True):
        raise Fail(f"{what}: the block that should carry the item: {rows}")
    require_single_tip(net, what, timeout=settle, want=rows[0]["hash"])
    return rows[0]


def compare_everywhere(net: A.Net, height: int, what: str) -> dict:
    """At `height`: the award table (counts and digest) and both cities' counters are the same on all ten nodes. (The note tree is bound
    into every block hash by `note_root`, and `agreement_at_every_height` compares every hash at the end and after each partition.)"""
    t = require_awards_agree(awards_on_all(net), height, what)
    a_acct = require_city_account_agrees(city_accounts(net, AWARD_CITY), f"{what} (city {AWARD_CITY})")
    s_acct = require_city_account_agrees(city_accounts(net, CITY), f"{what} (city {CITY})")
    return {"awards": t, "award_city": a_acct, "spend_city": s_acct}


@ends_on_liveness("mechanism3")
def cmd_mechanism3(a: argparse.Namespace, net: A.Net, res: dict) -> None:
    if net.n < 4:
        raise Fail("mechanism3 needs at least four nodes (a partition into two halves, a restart)")
    if not 1 <= a.m3_part_a < a.m3_part_b:
        raise Fail("--m3-part-a must be at least 1 and less than --m3-part-b (half B must be the heavier side)")
    if a.m3_burst < 2 or a.m3_while_down < 1:
        raise Fail("--m3-burst must be at least 2 and --m3-while-down at least 1")
    first = a.miner
    half_a, half_b = net.half("a"), net.half("b")
    second = (first + net.n // 2) % net.n
    say(f"mechanism3: an award signed by city {AWARD_CITY}'s LocalNet key on {net.n} nodes: stages across epochs, the released note SPENT, a cancellation; "
        f"a partition and heal and a restart; AGREEMENT only, never a rate or propagation")
    require_epoch_constants()
    res["epoch_constant_unchanged"] = {"mainnet": 43_200, "testnet": 1_440, "localnet": EPOCH_LEN}
    require_healthy(net)
    tip = require_single_tip(net, "start", timeout=60)
    res["start"] = tip
    stamp = time.strftime("%Y%m%dT%H%M%S")
    wdir = A.RUN / "wallets" / f"story-9-4-{stamp}"
    wp, wr = wdir / "payee.agcw", wdir / "recipient.agcw"
    kp, kr = pay("new", "--wallet", str(wp)), pay("new", "--wallet", str(wr))
    res["wallets"] = {"payee": {"pk": kp["pk"]}, "recipient": {"pk": kr["pk"]}}
    steps: list[dict] = res.setdefault("steps", [])

    # ---- walk until the award can be afforded: epoch 1 is the first with an entitlement (roster admission epoch 0: inflow(e) = e x annual / 12)
    need = blocks_to_epoch_start(tip["height"])
    if need:
        rows = mine(net, first, need)
        if len(rows) != need:
            raise Fail(f"agc_miner printed {len(rows)} of {need} funding blocks")
        tip = require_single_tip(net, "the funding walk", timeout=a.settle, want=rows[-1]["hash"])
    base = compare_everywhere(net, tip["height"], "before any award")
    require_award_shape(base["awards"], "before any award", live=0, releases=0)
    res["before_awards"] = base | {"tip": tip}

    registered_epoch = (tip["height"] + 1) // EPOCH_LEN
    if registered_epoch < 1:
        raise Fail(f"the award would be registered in epoch {registered_epoch}: no entitlement has accrued")
    expiry = registered_epoch + AWARD_EXPIRY_EPOCHS

    def offer_award(label: str) -> tuple[Path, dict]:
        path = wdir / f"{label}.json"
        r = item_accepted(pay("award", "--city", str(AWARD_CITY), "--total", str(AWARD_TOTAL), "--schedule", AWARD_SCHEDULE,
                              "--expiry-epoch", str(expiry), "--out", str(path), "--node", grpc_of(net, first)), f"award {label}")
        return path, r

    # ---- two awards in ONE block (the per-city limit is 2, D-816), both fit the epoch's cap: 20 AGC against a Z5 city's 33.33 AGC (10 % of its first month, D-209)
    award1, r1 = offer_award("award1")
    award2, r2 = offer_award("award2")
    blk = mine_item_block(net, first, a.settle, "the block that registers two awards")
    t = compare_everywhere(net, blk["height"], "after two awards")
    require_award_shape(t["awards"], "after two awards", live=2, releases=0, rows=2)
    steps.append({"step": "register two awards", "height": blk["height"], "epoch": blk["height"] // EPOCH_LEN, "commitments": [r1["commitment"], r2["commitment"]],
                  "award_wire_bytes": r1["wire_bytes"], "table": t["awards"], "award_city": t["award_city"]})
    say(f"  two awards of {AWARD_TOTAL // COIN} AGC registered in block {blk['height']} (epoch {blk['height'] // EPOCH_LEN}, expiry {expiry}) from city {AWARD_CITY}: "
        f"the same table (live 2) and counters on all {net.n} nodes")

    # ---- the first sync binds the payee (k1 signs it); nothing is paid
    item_accepted(pay("sync", "--award", str(award1), "--payee-pk", kp["pk"], "--node", grpc_of(net, first)), "sync of award 1")
    blk = mine_item_block(net, first, a.settle, "the block that syncs award 1")
    t = compare_everywhere(net, blk["height"], "after the first sync")
    require_award_shape(t["awards"], "after the first sync", live=2, releases=0)
    steps.append({"step": "first sync", "height": blk["height"], "table": t["awards"], "award_city": t["award_city"]})
    say(f"  award 1 synced to the payee in block {blk['height']}: nothing released, one award table on all {net.n} nodes")

    # ---- Story 9.12 (D-204 P-2): a FIRST release is refused until its sync is FIRST_RELEASE_DEPTH_LOCALNET blocks deep, so the chain's own
    # rule is waited out here: plain blocks on top of the sync, all ten nodes on one tip. (Release 1 is the only first release.)
    rows = mine(net, first, FIRST_RELEASE_DEPTH_LOCALNET)
    if len(rows) != FIRST_RELEASE_DEPTH_LOCALNET:
        raise Fail(f"agc_miner printed {len(rows)} of {FIRST_RELEASE_DEPTH_LOCALNET} blocks to bury the first sync")
    require_single_tip(net, "burying the first sync", timeout=a.settle, want=rows[-1]["hash"])
    say(f"  {FIRST_RELEASE_DEPTH_LOCALNET} blocks mined on the first sync: release 1 is the first release, and waits that deep (D-204 P-2)")

    # ---- release 1 (epoch of registration), then release 2 in the NEXT epoch
    released: list[dict] = []

    def release(n: int, via: int, what: str) -> dict:
        before_acct = require_city_account_agrees(city_accounts(net, AWARD_CITY), f"before {what}")
        item_accepted(pay("release", "--award", str(award1), "--n", str(n), "--node", grpc_of(net, via)), what)
        blk_ = mine_item_block(net, via, a.settle, f"the block that carries {what}")
        return {"block": blk_, "before": before_acct}

    rel1 = release(1, first, "release 1")
    t = compare_everywhere(net, rel1["block"]["height"], "after release 1")
    require_award_shape(t["awards"], "after release 1", releases=1)
    fee1 = require_outflow_moved(rel1["before"], t["award_city"], AWARD_TRANCHES[0], "release 1")
    released.append({"n": 1, "height": rel1["block"]["height"], "tranche": AWARD_TRANCHES[0], "fee": fee1})
    steps.append({"step": "release 1", "height": rel1["block"]["height"], "epoch": rel1["block"]["height"] // EPOCH_LEN, "table": t["awards"],
                  "award_city": t["award_city"], "tranche": AWARD_TRANCHES[0], "fee": fee1})
    say(f"  release 1 ({AWARD_TRANCHES[0] / COIN:g} AGC) in block {rel1['block']['height']}: city {AWARD_CITY}'s outflow moved by {AWARD_TRANCHES[0] / COIN:g} AGC + a {fee1}-unit fee on all {net.n} nodes")

    need = blocks_to_epoch_start(rel1["block"]["height"], min_epoch=rel1["block"]["height"] // EPOCH_LEN + 1)
    if need:
        rows = mine(net, first, need)
        if len(rows) != need:
            raise Fail(f"agc_miner printed {len(rows)} of {need} blocks")
        require_single_tip(net, "to the next epoch", timeout=a.settle, want=rows[-1]["hash"])
    rel2 = release(2, first, "release 2")
    t = compare_everywhere(net, rel2["block"]["height"], "after release 2")
    require_award_shape(t["awards"], "after release 2", releases=2)
    fee2 = require_outflow_moved(rel2["before"], t["award_city"], AWARD_TRANCHES[1], "release 2")
    if rel2["block"]["height"] // EPOCH_LEN <= rel1["block"]["height"] // EPOCH_LEN:
        raise Fail("release 2 is not in a later epoch than release 1: the schedule did not span epochs")
    released.append({"n": 2, "height": rel2["block"]["height"], "tranche": AWARD_TRANCHES[1], "fee": fee2})
    steps.append({"step": "release 2", "height": rel2["block"]["height"], "epoch": rel2["block"]["height"] // EPOCH_LEN, "table": t["awards"],
                  "award_city": t["award_city"], "tranche": AWARD_TRANCHES[1], "fee": fee2})
    say(f"  release 2 ({AWARD_TRANCHES[1] / COIN:g} AGC) in block {rel2['block']['height']}, epoch {rel2['block']['height'] // EPOCH_LEN}: the same on all {net.n} nodes")

    # ---- the payee SPENDS a minted note in a real payment (a real proof, built by the real wallet over the kept blocks)
    tip = require_single_tip(net, "before the spend", timeout=a.settle)
    spend_before = city_accounts(net, CITY)
    spend_before_acct = require_city_account_agrees(spend_before, "before the spend")
    built = pay("build", "--wallet", str(wp), "--to-wallet", str(wr), "--amount", str(SPEND_AMOUNT), "--city", str(CITY),
                "--kept-blocks", str(kept_blocks_of(net, first)), "--tip-height", str(tip["height"]), "--tip-hash", tip["hash"],
                "--out-dir", str(wdir), "--count", "1")
    if built["notes_held"] != 2 or sorted(int(n["amount"]) for n in built["held"]) != AWARD_TRANCHES[:2]:
        raise Fail(f"the payee should hold exactly the two released notes {AWARD_TRANCHES[:2]}, the kept blocks show {built['held']}")
    p0 = built["payments"][0]
    owed = int(p0["owed"])
    if owed <= 0:
        raise Fail(f"the spend owes nothing (owed {owed}): release 1's note is not older than the spending epoch")
    if p0["city"] != CITY or p0["epoch"] != (tip["height"] + 1) // EPOCH_LEN:
        raise Fail(f"the wallet built for epoch {p0['epoch']} city {p0['city']}: this script's constants have drifted")
    say(f"  the payee's wallet holds the two released notes (kept-block mirror); a REAL proof built to spend one ({p0['wire_bytes']} B), owed {owed}")

    # The wallet's OWN scan through every node's route (GetAgcPublicNotes) must find exactly those release notes.
    scans: dict[int, dict] = {}
    for i in range(net.n):
        copy = wdir / f"payee-route-node{i}.agcw"
        shutil.copyfile(wp, copy)
        scans[i] = pay("scan", "--wallet", str(copy), "--node", grpc_of(net, i))
    require_route_scan_agrees(scans, built["held"])
    say(f"  GetAgcPublicNotes on all {net.n} nodes: the payee's own scan finds the two release notes (leaf, amount, commitment equal to the kept-block mirror)")

    sub = pay("submit", "--payment", p0["file"], "--node", grpc_of(net, first))
    if sub.get("result") != "accepted":
        raise Fail(f"node {first} did not accept a payment that spends a released note: {sub}")
    blk = mine_item_block(net, first, a.settle, "the block that carries the spend")
    st = status_on_all(net, p0["file"])
    require_included_everywhere(st, blk["height"], "this", net.n)
    spend_after = city_accounts(net, CITY)
    require_counters_moved({i: v[0] for i, v in spend_before.items()}, {i: v[0] for i, v in spend_after.items()}, owed, "after the spend of a released note")
    dbl = pay("submit", "--payment", p0["file"], "--node", grpc_of(net, second))
    require_refused_verbatim(dbl, LOSER_REASON, f"the spent released note's payment offered again to node {second}")
    # and the recipient finds the 10-coin note, the payee its change, at one leaf on every node (the encrypted passes)
    b_scans, a_scans = {}, {}
    for i in range(net.n):
        cb = wdir / f"recipient-route-node{i}.agcw"
        shutil.copyfile(wr, cb)
        b_scans[i] = pay("scan", "--wallet", str(cb), "--node", grpc_of(net, i))
        a_scans[i] = pay("scan", "--wallet", str(wdir / f"payee-route-node{i}.agcw"), "--node", grpc_of(net, i))
    require_found_payment(b_scans, p0["recipient_commitment"], SPEND_AMOUNT, "the recipient of the released note's payment")
    require_found_payment(a_scans, p0["change_commitment"], int(p0["change_amount"]), "the payee's change", extra_notes=2)
    t = compare_everywhere(net, blk["height"], "after the spend")
    steps.append({"step": "spend a released note", "height": blk["height"], "nullifier": p0["nullifier"], "owed": owed,
                  "wire_bytes": p0["wire_bytes"], "city_counter_before": spend_before_acct[0], "city_counter_after": spend_after[0][0],
                  "table": t["awards"], "resubmit_reason": dbl["reason"], "recipient_leaf": b_scans[0]["notes"][0]["leaf_index"]})
    say(f"  the payee SPENT a released note in block {blk['height']}: nullifier spent on all {net.n} nodes by that payment, city {CITY}'s counter moved by exactly owed={owed}; "
        f"offered again to node {second}: {dbl['reason']!r}; the recipient's and the payee's own scans find the new notes")

    # ---- partition and heal: release 3 is offered to half B's miner ONCE THE PARTITION STANDS (Story 9.9 relays an admitted item to every
    # connected peer at once, so offering it before the bans would put it in both halves: D-140). Half B's chain carries it and half A's does not.
    mb = half_b[0]
    before3 = require_city_account_agrees(city_accounts(net, AWARD_CITY), "before release 3")

    def offer3() -> None:
        item_accepted(pay("release", "--award", str(award1), "--n", "3", "--node", grpc_of(net, mb)), "release 3 (offered to half B's miner, partition standing)")
    pdata: dict = {}

    def look(net_, ha, hb, sa, sb, r):
        ta = require_awards_agree(awards_on_all(net_, ha), sa["height"], "half A before the heal")
        tb = require_awards_agree(awards_on_all(net_, hb), sb["height"], "half B before the heal")
        if (ta["releases_made"], tb["releases_made"]) != (2, 3) or ta["digest"] == tb["digest"]:
            raise Fail(f"before the heal half A should hold 2 releases and half B 3, with different tables: A {ta} B {tb}")
        r["awards_before_heal"] = {"a": ta, "b": tb}
        say("  before the heal: half A's award table has 2 releases, half B's has 3 (release 3 is in B's chain only); each half agrees within itself")

    b = argparse.Namespace(**{**vars(a), "blocks_a": a.m3_part_a, "blocks_b": a.m3_part_b, "on_diverged": look, "on_partitioned": offer3})
    say(f"mechanism3 partition: A mines {a.m3_part_a}, B mines {a.m3_part_b}; release 3 is offered to node {mb} (half B) once the partition stands")
    cmd_partition_heal(b, net, pdata)
    if "awards_before_heal" not in pdata:
        raise Fail("the before-the-heal look never ran: each half's award table went unchecked")
    res["partition"] = pdata
    tip = require_single_tip(net, "after the heal", timeout=a.settle)
    t = compare_everywhere(net, tip["height"], "after the heal")
    require_award_shape(t["awards"], "after the heal", releases=3, rows=2)
    fee3 = require_outflow_moved(before3, t["award_city"], AWARD_TRANCHES[2], "release 3 after the heal")
    released.append({"n": 3, "tranche": AWARD_TRANCHES[2], "fee": fee3})
    steps.append({"step": "heal", "height": tip["height"], "table": t["awards"], "award_city": t["award_city"], "release3_fee": fee3})
    say(f"  healed onto B's chain: release 3 ({AWARD_TRANCHES[2] / COIN:g} AGC) is in every node's table exactly once (releases 3, outflow +{AWARD_TRANCHES[2] / COIN:g} AGC + fee); one award table on all {net.n} nodes")

    # ---- cancel the second award: its encumbrance is released, no money moves (only the item's fee)
    before_c = require_city_account_agrees(city_accounts(net, AWARD_CITY), "before the cancellation")
    table_before_c = t["awards"]
    item_accepted(pay("cancel", "--award", str(award2), "--node", grpc_of(net, first)), "cancel of award 2")
    blk = mine_item_block(net, first, a.settle, "the block that cancels award 2")
    t = compare_everywhere(net, blk["height"], "after the cancellation")
    require_award_shape(t["awards"], "after the cancellation", releases=3, rows=2)
    if t["awards"]["live"] >= table_before_c["live"]:
        raise Fail(f"the cancellation moved no award out of the live set: {table_before_c} -> {t['awards']}")
    if t["awards"]["digest"] == table_before_c["digest"]:
        raise Fail("the cancellation left the award table digest unchanged")
    d_out = t["award_city"][1] - before_c[1]
    if not 0 <= d_out < FEE_BOUND or t["award_city"][0] != before_c[0]:
        raise Fail(f"a cancellation moves no money: city {AWARD_CITY}'s outflow moved by {d_out} (only the item's fee is allowed)")
    steps.append({"step": "cancel award 2", "height": blk["height"], "table_before": table_before_c, "table": t["awards"], "outflow_moved_by_fee_only": d_out})
    say(f"  award 2 cancelled in block {blk['height']}: out of the live set ({table_before_c['live']} -> {t['awards']['live']}), digest changed, outflow moved by the {d_out}-unit fee only, on all {net.n} nodes")

    # ---- a standing award rides through the restart
    registered3 = (blk["height"] + 1) // EPOCH_LEN
    expiry3 = registered3 + AWARD_EXPIRY_EPOCHS
    r3 = item_accepted(pay("award", "--city", str(AWARD_CITY), "--total", str(AWARD_TOTAL), "--schedule", AWARD_SCHEDULE, "--expiry-epoch", str(expiry3),
                           "--out", str(wdir / "award3.json"), "--node", grpc_of(net, first)), "award 3")
    blk = mine_item_block(net, first, a.settle, "the block that registers award 3")
    t = compare_everywhere(net, blk["height"], "after award 3")
    require_award_shape(t["awards"], "after award 3", rows=3)
    if t["awards"]["live"] < 1:
        raise Fail(f"award 3 is not live: {t['awards']}")
    steps.append({"step": "standing award", "height": blk["height"], "commitment": r3["commitment"], "table": t["awards"]})
    say(f"  award 3 registered in block {blk['height']} (live, never released): it must survive the restart")

    # ---- restart: SIGKILL a node mid-burst, restart it, and the award table is again the same on all ten
    rb = argparse.Namespace(**{**vars(a), "burst": a.m3_burst, "while_down": a.m3_while_down})
    rr: dict = {}
    cmd_restart(rb, net, rr)
    res["restart"] = rr
    tip = require_single_tip(net, "after the restart", timeout=a.rejoin_timeout)
    t = compare_everywhere(net, tip["height"], "after the restart")
    require_award_shape(t["awards"], "after the restart", releases=3, rows=3)
    victim = rb.node if rb.node is not None else net.n - 1
    own = require_awards_agree(awards_on_all(net, [victim]), tip["height"], f"the restarted node {victim} alone")
    if own["digest"] != t["awards"]["digest"]:
        raise Fail(f"the restarted node {victim}'s award table differs from the others'")
    steps.append({"step": "restart", "height": tip["height"], "victim": victim, "table": t["awards"], "award_city": t["award_city"]})
    say(f"  node {victim} killed mid-burst and restarted: its award table (live {t['awards']['live']}, settled {t['awards']['settled']}, tombstones {t['awards']['tombstones']}, "
        f"releases {t['awards']['releases_made']}) and both cities' counters equal the other nine's")

    res["released"] = released
    res["agreement"] = agreement_at_every_height(net)
    require_healthy(net)
    res["legacy_tips_after"] = require_legacy_unmoved(net)
    res["not_shown"] = {"relay": "items reach ONE node's lane and travel only in the block that carries them (Story 9.9 relays them)",
                        "encumbrance": "the cancelled award's release shows in the award table (live to settled) and its digest, not in a read of the city's available balance (no node read exposes it)",
                        "i9": "nothing here clears I-9: the circuit and the award format are [CANDIDATE]"}
    say(f"  all {net.n} nodes agree at every height 0..{res['agreement']['tip_height']}; every engine healthy; negative control: {legacy_verdict(res['legacy_tips_after'])}")


def pair_wallet(*args: str, wdir: Path, name: str, stdin: str, node: int | None = None, net: A.Net | None = None, timeout: int = 900) -> str:
    """Story 24.7b: run the real `agc-wallet` (never `agc_pay`: only the shipped wallet keeps pair state in its file) on wallet `name` in `wdir`, return its stdout."""
    exe = A.ROOT / "wallet" / "target" / "release" / "agc-wallet"
    if not exe.exists():
        raise Fail(f"{exe} is missing: build it (cd wallet && cargo build --release)")
    # A folder a wallet: outbox/ and archive/ sit beside the wallet file, and a wallet does not scan beside another wallet's sealed payments.
    (wdir / name).mkdir(exist_ok=True)
    cmd = [str(exe), "--wallet", str(wdir / name / f"{name}.agcw"), "--passphrase-stdin", *args, "--network", "local"]
    if node is not None and net is not None:
        cmd += ["--node", grpc_of(net, node), "--allow-plaintext"]
    r = subprocess.run(cmd, input=stdin, capture_output=True, text=True, timeout=timeout)
    if r.returncode != 0:
        raise Fail(f"agc-wallet {args[0]} on {name} failed: {(r.stderr or r.stdout).strip()[-600:]}")
    return r.stdout


def pair_address_pk(address: str) -> str:
    """The 32-byte note key inside a pair address (version byte, then pk): the one the miner's coinbase pays."""
    alphabet = "123456789ABCDEFGHJKLMNPQRSTUVWXYZabcdefghijkmnopqrstuvwxyz"
    n = 0
    for c in address:
        n = n * 58 + alphabet.index(c)
    raw = n.to_bytes((n.bit_length() + 7) // 8, "big")
    return raw[1:33].hex()


@ends_on_liveness("pair-restore")
def cmd_pair_restore(a: argparse.Namespace, net: A.Net, res: dict) -> None:
    """Story 24.7b T2 (D-848, D-901 items 3 and 4): the pair-key payment through the shipped `agc-wallet send --node`, and what a restore does, on the ten nodes.
    Written in the no-test window (founder, 2026-12-09) and NOT yet run: the run is owed (an internal planning record (not published)).

    A pays B a FIRST payment (the node reports 1,551 B: the 800 B handshake rides on it); once it is confirmed A pays B again and the payment is a REPEAT (751 B,
    a 4 B tag, no trailer) that B's own scan finds. A copy of A's wallet FILE taken before the repeats, scanned, meets A's own payments it did not build and discards
    its pair keys, so its next payment is a first payment again (1,551 B), never a repeat that would reuse a tag. B restored from its seed alone finds the same
    notes as B's live file and pays A a first payment. Loopback proves the wallet's rules and the wire lengths, not propagation."""
    if net.n < 2:
        raise Fail("pair-restore needs at least two nodes")
    node = a.miner
    say(f"pair-restore: the shipped wallet's pair-key payments through node {node}, a restore from an old file and from the seed")
    res["node_constants"] = require_node_constants()
    require_healthy(net)
    res["start"] = require_single_tip(net, "start", timeout=60)
    wdir = A.RUN / "wallets" / f"story-24-7b-{time.strftime('%Y%m%dT%H%M%S')}"
    wdir.mkdir(parents=True)
    ack = "I understand that losing my seed means losing my coins permanently"
    passphrase = "pair-leg-passphrase"
    confirm_depth = a.pair_confirm_depth      # the wallet's CONFIRM_DEPTH (wallet/src/pair_state.rs), a wallet constant the node does not print
    amount = str(10 * 10**9)
    # A payment may take one note or two (the wallet chooses): accept either length of the shape, as `first_payments_in` does, and never type the length.
    first_lens, repeat_lens = (WIRE_ONE_INPUT_FIRST, WIRE_TWO_INPUT_FIRST), (WIRE_ONE_INPUT, WIRE_TWO_INPUT)

    def create(name: str) -> tuple[str, str]:
        out = pair_wallet("create", wdir=wdir, name=name, stdin=f"{passphrase}\n{passphrase}\n{ack}\n")
        found = re.search(r"Your address: (\S+)", out)
        if found is None:
            raise Fail(f"agc-wallet create for {name} printed no `Your address:` line: {out[-400:]!r}")
        address = found.group(1)
        words = [m.group(1) for m in re.finditer(r"^\s*\d+\. (\S+)$", out, re.M)]
        if len(words) < 12:
            raise Fail(f"the wallet showed {len(words)} seed words for {name}")
        return address, " ".join(words)

    def scan(name: str) -> list[str]:
        out = pair_wallet("scan", wdir=wdir, name=name, stdin=passphrase + "\n", node=node, net=net)
        return [line for line in out.splitlines() if line.startswith("Found a payment")] + (["PAIRS_DISCARDED"] if "no record of building" in out else [])

    def send(name: str, to: str, what: str) -> int:
        out = pair_wallet("send", "--to", to, "--amount", amount, "--city", str(CITY), wdir=wdir, name=name, stdin=passphrase + "\n", node=node, net=net)
        m = re.search(r"in a payment of (\d+) bytes", out)
        if not m:
            raise Fail(f"{what}: the wallet did not say how large the payment was: {out[-400:]}")
        return int(m.group(1))

    def mined(n: int, what: str) -> dict:
        rows = mine(net, node, n)
        if len(rows) != n:
            raise Fail(f"{what}: agc_miner printed {len(rows)} of {n} blocks")
        require_single_tip(net, what, timeout=a.settle, want=rows[-1]["hash"])
        return rows[-1]

    addr_a, _seed_a = create("a")
    addr_b, seed_b = create("b")
    tag = "44" * 32
    fund = mine(net, node, a.fund, coinbase=(pair_address_pk(addr_a), tag))
    tip = agc_tip(net, node)
    if not tip or len(fund) != a.fund:
        raise Fail(f"funding A: {len(fund)} of {a.fund} blocks, tip {tip}")
    want_tip = filler_target(fund[-1]["height"])
    if want_tip > tip["height"]:
        mine(net, node, want_tip - tip["height"])
    require_single_tip(net, "after funding", timeout=a.settle)
    scan("a")

    # 1. a FIRST payment: its handshake rides on it
    first = send("a", addr_b, "A's first payment to B")
    require_wire_bytes(first, first_lens, "A's first payment to B")
    blk = mined(1, "the first payment's block")
    res["first_payment"] = {"wire_bytes": first, "block": blk["height"]}
    mined(confirm_depth + 1, "the first payment confirms")
    scan("a")
    old = "a-old"
    (wdir / old).mkdir()
    shutil.copyfile(wdir / "a" / "a.agcw", wdir / old / f"{old}.agcw")           # the file as it stands BEFORE any repeat: the "old store file"

    # 2. REPEAT payments: 751 B, no trailer, found by B's own scan
    repeats = []
    for i in range(2):
        n = send("a", addr_b, f"A's repeat {i + 1}")
        require_wire_bytes(n, repeat_lens, f"A's repeat {i + 1}: the pair is confirmed, so no handshake")
        mined(1, f"repeat {i + 1}'s block")
        repeats.append(n)
        scan("a")
    found_b = scan("b")
    if len([f for f in found_b if f.startswith("Found")]) != 3:
        raise Fail(f"B found {found_b}; the first payment and both repeats were expected")
    res["repeats"] = {"wire_bytes": repeats, "b_found": found_b}
    say(f"  first payment {first} B, repeats {repeats} B; B's own scan finds all three")

    # 3. the OLD file: its scan meets A's two payments it did not build, discards its pair keys, and its next payment is a first payment again
    got_old = scan(old)
    if "PAIRS_DISCARDED" not in got_old:
        raise Fail(f"the old copy of A's wallet did not say it discarded its pair keys: {got_old}")
    again = send(old, addr_b, "the old file's next payment to B")
    require_wire_bytes(again, first_lens, "the old file's payment: a first payment again, never a repeat that reuses a tag")
    mined(1, "the old file's payment's block")
    res["old_store_file"] = {"discarded": True, "next_payment_wire_bytes": again}
    say(f"  an old copy of A's file discarded its pair keys on its scan; its next payment is {again} B (a new handshake)")

    # 4. a RESTORE from the seed: B's notes come back the same, and B's next payment is a first payment
    scan("b")
    # The coins, not the reminder a wallet prints until its seed backup is confirmed: a wallet restored FROM its seed never prints it.
    def listing(name: str) -> list[str]:
        return [x for x in pair_wallet("list", wdir=wdir, name=name, stdin=passphrase + "\n").splitlines() if not x.startswith("Your seed backup is not confirmed.")]

    live_b = listing("b")
    if not any(x.startswith("Total: ") for x in live_b):
        raise Fail(f"B's live file lists no total: {live_b}")
    restored = "b-restored"
    pair_wallet("restore", wdir=wdir, name=restored, stdin=f"{seed_b}\n{passphrase}\n{passphrase}\n")
    scan(restored)
    if listing(restored) != live_b:
        raise Fail("B restored from its seed lists different notes than B's live file")
    back = send(restored, addr_a, "the restored B's first payment to A")
    require_wire_bytes(back, first_lens, "the restored B holds no pair key: its payment to A is a first payment")
    mined(1, "the restored B's payment's block")
    res["seed_restore"] = {"same_listing": True, "next_payment_wire_bytes": back}
    say(f"  B restored from its seed lists what the live B lists; its next payment is {back} B (a new handshake)")
    res["agreement"] = agreement_at_every_height(net)
    require_healthy(net)
    say(f"  all {net.n} nodes agree at every height 0..{res['agreement']['tip_height']}")


# --------------------------------------------------------------------------------------------------------------
RESULT_NAME = {"pair-restore": "pair_restore_24_7b", "prune": "prune_6_4", "foundation-signer": "foundation_signer_e2e", "payment": "agc_live_3_3d", "mechanism4": "mechanism4_e2e", "mechanism3": "mechanism3_e2e", "relay": "relay_e2e", "mvp": "mvp_acceptance", "young-city-cap": "young_city_cap", "term-boundary": "term_boundary_e2e", "authority-sign": "authority_sign_16_7", "authority-hybrid": "authority_hybrid_23_7", "sync-pieces": "sync_pieces_16_25", "relay-compact": "relay_compact_4_7", "checkpoint-door": "checkpoint_door_16_17", "eclipse": "eclipse_16_17", "hostile-peer": "hostile_peer_18_11", "list-activation": "list_activation_18_18", "wallet-live": "wallet_live_21_28", "pow-legs": "pow_legs_19_17"}


# --------------------------------------------------------------------------------------------------------------
# foundation-signer (Story 8.7d, D-206, DW-529): a feature binary refuses `--network testnet`, before any database opens
# --------------------------------------------------------------------------------------------------------------
FOUNDATION_SEED = b"AGC-LOCALNET-WORTHLESS-FDN-KEY-1"      # 32 ASCII bytes: node/base_layer/core/src/chain_storage/foundation/localnet_signer.rs
FOUNDATION_REFUSAL = "honoured on LocalNet alone"          # the refusal's own words (`FoundationStoreError::LocalnetSignerOffLocalnet`)


@ends_on_liveness("foundation-signer")
def cmd_foundation_signer(a: argparse.Namespace, net: A.Net, res: dict) -> None:
    if a.skip_foundation_signer:
        say("foundation-signer: disabled (--skip-foundation-signer)")
        return
    node_bin = (net.cfg.get("build") or {}).get("agc_node_bin") or str(A.ROOT / "node/target/release/agc_node")
    carries = FOUNDATION_SEED in Path(node_bin).read_bytes()
    say(f"foundation-signer: {node_bin} carries the LocalNet Foundation signer (the published seed is in the binary): {'ON' if carries else 'OFF'}")
    res["localnet_foundation_signer"] = "on" if carries else "off"
    if not carries:
        raise Fail(f"{node_bin} was built WITHOUT the localnet-foundation-signer feature, so there is nothing to refuse and this leg would pass "
                   f"vacuously. Build it with `testnet/scripts/up.sh --build` (which adds the feature) or `cd node && cargo build --release "
                   f"--features localnet-foundation-signer -p agc_node --bins`, or skip this leg with --skip-foundation-signer")
    import tempfile
    with tempfile.TemporaryDirectory(prefix="agc-foundation-signer-") as base:
        say("foundation-signer: starting the SAME binary with --network testnet; it must refuse")
        try:
            p = subprocess.run([node_bin, "-b", base, "--network", "testnet", "--non-interactive-mode", "--disable-splash-screen"],
                               stdin=subprocess.DEVNULL, capture_output=True, text=True, timeout=a.rejoin_timeout)
        except subprocess.TimeoutExpired:
            raise Fail(f"the feature binary was still running {a.rejoin_timeout:.0f}s after it was started on --network testnet: it did not refuse")
        out = (p.stdout or "") + (p.stderr or "")
        res["testnet_start"] = {"exit_code": p.returncode, "output_tail": out[-600:]}
        if p.returncode == 0:
            raise Fail("the feature binary exited 0 on --network testnet: it did not refuse")
        if FOUNDATION_REFUSAL not in out:
            raise Fail(f"the feature binary exited {p.returncode} on --network testnet, but not with the signer's refusal ({FOUNDATION_REFUSAL!r}); "
                       f"some other failure would make this leg pass for the wrong reason. Output tail: {out[-400:]!r}")
        # Before a database opens: no identity was made and no chain database or AGC state directory exists under the base path.
        made = sorted(str(q.relative_to(base)) for q in Path(base).rglob("*") if q.name in ("base_node_id.json", "db", "agc_state", "agc"))
        res["testnet_start"]["created_before_refusing"] = made
        if made:
            raise Fail(f"the feature binary refused --network testnet but only AFTER it created {made}: the refusal must come before any database opens")
        say(f"  refused (exit {p.returncode}) with the signer's message, and created no identity or database")


# --------------------------------------------------------------------------------------------------------------
# authority-sign (Story 16.7, DW-707): `agc_sign` signs a Foundation payment OFFLINE, a node that does not mine takes it, ten nodes agree
# --------------------------------------------------------------------------------------------------------------
SIGN = BIN / "agc_sign"
FOUNDATION_SEEDS = [b"AGC-LOCALNET-WORTHLESS-FDN-KEY-1", b"AGC-LOCALNET-WORTHLESS-FDN-KEY-2", b"AGC-LOCALNET-WORTHLESS-FDN-KEY-3"]   # localnet_signer.rs: published, worthless
FOUNDATION_SLH_LABEL = b"AGC/v1/localnet-foundation-slh"   # Story 23.4: the label the published signers' SLH-DSA material is derived from (localnet_signer.rs)


def foundation_key_file_text(n: int) -> str:
    """The hybrid key file of the n-th published LocalNet Foundation signer (n from 1): 160 hex characters, the Ed25519 seed then the first 48 bytes of
    SHA-512(label ‖ n as u32 LE). Published and worthless."""
    return FOUNDATION_SEEDS[n - 1].hex() + hashlib.sha512(FOUNDATION_SLH_LABEL + n.to_bytes(4, "little")).digest()[:48].hex() + "\n"


def sign_tool(*args: str, check: bool = True) -> subprocess.CompletedProcess:
    """Run `agc_sign` (Story 16.7). It signs offline, builds no preimage and talks to a node only in `submit`; a failure is a Fail carrying its stderr."""
    if not SIGN.exists():
        raise Fail(f"{SIGN} is missing: build it (cd node && cargo build --release -p agc_node --bins --features localnet-foundation-signer)")
    try:
        # No terminal on standard input: agc_sign shows what it signs and does not wait for a typed answer.
        r = subprocess.run([str(SIGN), *args], stdin=subprocess.DEVNULL, capture_output=True, text=True, timeout=300)
    except subprocess.TimeoutExpired as e:
        raise Fail(f"agc_sign {args[0]} did not finish within 300s") from e
    if check and r.returncode != 0:
        raise Fail(f"agc_sign {args[0]} failed: {r.stderr.strip()[-600:]}")
    return r


def kept_blocks_hold(net: A.Net, i: int, wire_hex: str) -> list[str]:
    """The kept-block files of node `i` that contain the item's exact wire bytes: a block carried THIS item, signatures and all."""
    wire = bytes.fromhex(wire_hex)
    return sorted(q.name for q in kept_blocks_of(net, i).glob("*.agcblock") if wire in q.read_bytes())


@ends_on_liveness("authority-hybrid")
def cmd_authority_hybrid(a: argparse.Namespace, net: A.Net, res: dict) -> None:
    """Story 23.7 (D-844): every authority item signed hybrid, on ten processes, with a forged copy of each half refused by every node (authority_hybrid.py)."""
    import authority_hybrid  # noqa: PLC0415

    authority_hybrid.run(a, net, res, sys.modules[__name__])


@ends_on_liveness("authority-sign")
def cmd_authority_sign(a: argparse.Namespace, net: A.Net, res: dict) -> None:
    """The set the node binary carries decides the run. **Run A** (`up.sh --build`, the 1-of-1 published key): the payment is signed by `agc_sign` with a hex-seed
    file of `FOUNDATION_SEED`, verified, submitted to a node that does NOT mine and mined elsewhere; all ten nodes agree. **Run B** (`AGC_FOUNDATION_MULTISIG=1
    up.sh --build`, the 2-of-3 published set): two partials at indices 0 and 2 are combined, verified, submitted and mined; ten nodes agree, the block carries
    the payment with its two signatures, and a single partial, a repeated index and an out-of-order list are each refused by the NODE, its reason recorded.
    AGREEMENT and ARITHMETIC only; loopback proves agreement, not propagation; nothing is audited (I-9)."""
    if net.n < 3:
        raise Fail("authority-sign needs at least three nodes (a submitter, a miner and a bystander)")
    miner = a.miner
    submitter = (miner + net.n // 2) % net.n
    if submitter == miner:
        raise Fail("the submitting node must not be the mining node")
    node_bin = Path((net.cfg.get("build") or {}).get("agc_node_bin") or str(A.ROOT / "node/target/release/agc_node"))
    blob = node_bin.read_bytes()
    carries = [seed in blob for seed in FOUNDATION_SEEDS]
    if not carries[0]:
        raise Fail(f"{node_bin} carries no LocalNet Foundation signer: there is nothing to sign with. Build with `testnet/scripts/up.sh --build`")
    if carries[1] != carries[2]:
        raise Fail(f"{node_bin} carries one of the 2-of-3 set's extra seeds but not the other: a broken build")
    multisig = carries[1] and carries[2]
    res["foundation_set_in_the_build"] = "2-of-3 (localnet-foundation-multisig)" if multisig else "1-of-1 (localnet-foundation-signer)"
    say(f"authority-sign: the node binary carries the {res['foundation_set_in_the_build']} set; agc_sign signs, a payment is submitted to node {submitter} "
        f"(which mines nothing) and mined at node {miner}")
    require_healthy(net)
    res["start"] = require_single_tip(net, "start", timeout=60)
    res["submitter"], res["miner"] = submitter, miner
    # The published hybrid keys as key files in the run dir (mode 0600). They are worthless, and are what a release `agc_sign` cannot carry.
    keydir = A.RUN / "authority-sign"
    keydir.mkdir(parents=True, exist_ok=True)
    keys = []
    for n in range(len(FOUNDATION_SEEDS)):
        kf = keydir / f"foundation-seed-{n + 1}.hex"
        kf.write_text(foundation_key_file_text(n + 1))
        kf.chmod(0o600)
        keys.append(str(kf))
    # a block or two, so the Foundation holds its balance
    mine(net, miner, 3)
    tip = require_single_tip(net, "after three blocks", timeout=a.settle)
    f0 = require_foundation_agreement(net, tip["height"])
    want_set = (3, 2) if multisig else (1, 1)
    if (len(f0["signers"]), f0["threshold"]) != want_set:
        raise Fail(f"the nodes' Foundation set is {len(f0['signers'])} signer(s) at threshold {f0['threshold']}, the build says {want_set}")
    if int(f0["balance"]) <= 0:
        raise Fail(f"the Foundation has no balance at height {tip['height']}: {f0['balance']}")
    res["foundation_before"] = {k: f0[k] for k in ("balance", "paid", "threshold", "tip_height", "digest")} | {"signers": len(f0["signers"])}
    to_pk = "00" * 31 + "01"
    amount = 10 * COIN
    node_grpc = grpc_of(net, submitter)
    steps: list[dict] = res.setdefault("steps", [])

    def pay_args(seq: int, *extra: str) -> list[str]:
        return ["foundation-pay", "--network", "localnet", "--seq", str(seq), "--amount", str(amount), "--to-pk", to_pk,
                "--purpose", f"agc_sign ten-node leg, payment {seq}", "--expiry-height", str(int(tip["height"]) + 10_000), *extra]  # Story 17.19: at most carrying height + 10,080

    def verified(file: Path, what: str) -> str:
        v = sign_tool("verify", "--network", "localnet", f"@{file}")
        say(f"  verify ({what}): {v.stdout.strip()}")
        return v.stdout.strip()

    def land(seq: int, wire_hex: str, what: str) -> dict:
        sub = sign_tool("submit", "--grpc", node_grpc, f"@{wire_file[seq]}")
        say(f"  submit ({what}): {sub.stdout.strip()}")
        time.sleep(a.item_wait)            # the relay (kind 5) carries it to every node, the miner's lane included
        blk = mine(net, miner, 1)
        h = blk[-1]["height"]
        fnd = settled_everywhere(net, h)
        if fnd["paid"] != seq + 1:
            raise Fail(f"{what}: paid is {fnd['paid']} on the network, expected {seq + 1}: the block mined at node {miner} does not carry the payment offered to node {submitter}")
        holders = {i: kept_blocks_hold(net, i, wire_hex) for i in range(net.n)}
        none = sorted(i for i, hs in holders.items() if not hs)
        if none:
            raise Fail(f"{what}: nodes {none} hold no kept block carrying the exact payment bytes")
        return {"height": h, "paid": fnd["paid"], "balance_after": fnd["balance"], "digest": fnd["digest"], "submit": sub.stdout.strip(),
                "kept_block_files_on_node_0": holders[0]}

    wire_file: dict[int, Path] = {}
    if not multisig:
        # ---------------- Run A: 1-of-1 ----------------
        seq = int(f0["paid"])
        out = keydir / f"pay-{seq}.hex"
        wire_file[seq] = out
        r = sign_tool(*pay_args(seq, "--key-file", keys[0], "--out", str(out)))
        wire_hex = r.stdout.strip()
        v = verified(out, "1-of-1 payment")
        step = land(seq, wire_hex, "the 1-of-1 payment") | {"step": "Run A: a 1-of-1 payment signed by agc_sign", "seq": seq, "verify": v, "wire_bytes": len(wire_hex) // 2}
        # a replay of the same sequence number is refused by the node, its reason recorded
        rep = sign_tool("submit", "--grpc", node_grpc, f"@{out}", check=False)
        if rep.returncode == 0:
            raise Fail("the node accepted a replay of an already-paid sequence number")
        step["replay_refused"] = (rep.stderr or rep.stdout).strip()
        steps.append(step)
        say(f"  paid = {step['paid']} and one digest on all {net.n} nodes; the replay is refused: {step['replay_refused'][:160]}")
    else:
        # ---------------- Run B: 2-of-3 ----------------
        seq = int(f0["paid"])
        parts = {}
        for idx in (0, 2):
            out = keydir / f"pay-{seq}-part{idx}.hex"
            sign_tool(*pay_args(seq, "--partial", "--signer-index", str(idx), "--key-file", keys[idx], "--out", str(out)))
            parts[idx] = out
        joined = keydir / f"pay-{seq}.hex"
        wire_file[seq] = joined
        c = sign_tool("combine", f"@{parts[0]}", f"@{parts[2]}", "--network", "localnet", "--out", str(joined))
        wire_hex = c.stdout.strip()
        v = verified(joined, "2-of-3 payment, partials 0 and 2")
        if "2 signature(s)" not in v:
            raise Fail(f"the joined payment does not say two signatures: {v}")
        step = land(seq, wire_hex, "the 2-of-3 payment") | {"step": "Run B: partials 0 and 2 combined, submitted, mined", "seq": seq, "verify": v, "wire_bytes": len(wire_hex) // 2,
                                                              "signatures": 2}
        steps.append(step)
        say(f"  paid = {step['paid']} and one digest on all {net.n} nodes; the block carries the payment with its two signatures")
        # the node's refusals, for payment seq+1 (so the sequence number is right and only the signatures are wrong)
        seq2 = seq + 1
        part_files = {}
        for idx in (0, 1):
            out = keydir / f"pay-{seq2}-part{idx}.hex"
            sign_tool(*pay_args(seq2, "--partial", "--signer-index", str(idx), "--key-file", keys[idx], "--out", str(out)))
            part_files[idx] = out
        p0, p1 = (part_files[i].read_text().strip() for i in (0, 1))
        entry = 2 * 7924   # hex characters of one signature on the wire: a 4-byte index and the 7,920-byte hybrid signature (Story 23.4)
        e0, e1 = p0[-entry:], p1[-entry:]
        head = p0[:-entry - 4]
        hand_made = {
            "a single partial (threshold 2 not met)": p0,
            "the same signer twice [(0,s),(0,s)]": head + "0200" + e0 + e0,
            "indices out of order [(1,s1),(0,s0)]": head + "0200" + e1 + e0,
        }
        refusals = {}
        for what, hexline in hand_made.items():
            f = keydir / f"refused-{len(refusals)}.hex"
            f.write_text(hexline + "\n")
            r = sign_tool("submit", "--grpc", node_grpc, f"@{f}", "--kind", "foundation-payment", check=False)
            if r.returncode == 0:
                raise Fail(f"the node accepted {what}")
            refusals[what] = (r.stderr or r.stdout).strip()
            say(f"  refused by the node: {what}: {refusals[what][:200]}")
        want = {"a single partial (threshold 2 not met)": "threshold", "the same signer twice [(0,s),(0,s)]": "strictly increasing",
                "indices out of order [(1,s1),(0,s0)]": "strictly increasing"}
        for what, word in want.items():
            if word not in refusals[what].lower():
                raise Fail(f"the node refused {what}, but not for the signature rule ({word!r} is not in its reason): {refusals[what][:300]}")
        step2 = {"step": "Run B: the node refuses what the signature rule refuses", "seq": seq2, "refusals": refusals}
        # nothing moved: the three refusals changed no state
        tip_now = require_single_tip(net, "after the refusals", timeout=a.settle)
        f_now = require_foundation_agreement(net, tip_now["height"])
        if f_now["paid"] != seq2:
            raise Fail(f"a refused payment moved the Foundation's paid counter to {f_now['paid']} (expected {seq2})")
        steps.append(step2)
    require_healthy(net)
    res["agreement"] = agreement_at_every_height(net)
    res["legacy_tips_after"] = require_legacy_unmoved(net)
    res["notes"] = {"scope": "LocalNet only: the TestNet Foundation key is a genesis input and a throwaway key there would move TestNet's genesis; that leg is a RUNBOOK for the founder (docs/authority-keys.md), NOT DONE",
                    "i9": "nothing here clears I-9; the keys are PUBLISHED and worthless"}
    say(f"  all {net.n} nodes agree at every height 0..{res['agreement']['tip_height']}; every engine healthy")


# --------------------------------------------------------------------------------------------------------------
# relay (Story 9.9, D-136/D-138): a payment and an award submitted to a node that does NOT mine, mined elsewhere, agreed by all
# --------------------------------------------------------------------------------------------------------------
@ends_on_liveness("relay")
def cmd_relay(a: argparse.Namespace, net: A.Net, res: dict) -> None:
    if net.n < 3:
        raise Fail("relay needs at least three nodes (a submitter, a miner and a bystander)")
    miner = a.miner
    submitter = (miner + net.n // 2) % net.n
    if submitter == miner:
        raise Fail("the submitting node must not be the mining node")
    say(f"relay: a real payment and a signed award submitted to node {submitter}, which mines NOTHING; one block mined at node {miner} must carry both; "
        f"asserted on all {net.n} nodes")
    require_healthy(net)
    res["start"] = require_single_tip(net, "start", timeout=60)
    res["submitter"], res["miner"] = submitter, miner
    stamp = time.strftime("%Y%m%dT%H%M%S")
    wdir = A.RUN / "wallets" / f"story-9-9-{stamp}"
    wa, wb = wdir / "a.agcw", wdir / "b.agcw"
    ka, kb = pay("new", "--wallet", str(wa)), pay("new", "--wallet", str(wb))
    tag = "33" * 32

    # ---- fund A at the miner (the submitter mines nothing, ever), and age the coinbases past an epoch boundary
    fund = mine(net, miner, a.fund, coinbase=(ka["pk"], tag))
    if len(fund) != a.fund:
        raise Fail(f"agc_miner printed {len(fund)} of {a.fund} funding blocks")
    tip = agc_tip(net, miner)
    if not tip:
        raise Fail(f"node {miner} does not answer")
    want_tip = filler_target(fund[-1]["height"])
    if want_tip > tip["height"]:
        mine(net, miner, want_tip - tip["height"])
    tip = require_single_tip(net, "after funding", timeout=a.settle)
    if tip["height"] != want_tip:
        raise Fail(f"the network is at {tip['height']}, expected {want_tip} (something else is mining?)")
    built = pay("build", "--wallet", str(wa), "--to-wallet", str(wb), "--amount", str(100 * 10**9), "--city", str(CITY),
                "--kept-blocks", str(kept_blocks_of(net, miner)), "--tip-height", str(tip["height"]), "--tip-hash", tip["hash"],
                "--out-dir", str(wdir), "--count", "1")
    if len(built.get("payments", [])) != 1:
        raise Fail(f"agc_pay build returned {len(built.get('payments', []))} payments, expected 1")
    p0 = built["payments"][0]
    owed = int(p0["owed"])
    if owed <= 0:
        raise Fail(f"the payment owes nothing (owed {owed}): the funding did not age past an epoch boundary")
    city_before = counters_on_all(net, CITY)
    if len(set(city_before.values())) != 1:
        raise Fail(f"the nodes disagree about city {CITY}'s counter before the payment: {city_before}")

    # ---- the payment goes to the SUBMITTER only; it must reach every node's pool (a relay, after admission, hop by hop)
    sub = pay("submit", "--payment", p0["file"], "--node", grpc_of(net, submitter))
    if sub.get("result") != "accepted":
        raise Fail(f"node {submitter} did not accept a real payment: {sub}")
    t0 = time.monotonic()
    # Story 16.31 (L2): the quiet window. Nothing is mining (the submitter mines nothing and the miner has not run since funding), so a payment that reaches a pool did so by RELAY.
    # The bound is the node's own relay retry arithmetic (liveness.l2_bound), not `--relay-wait`.
    l2row = liveness_l2(net, "relay", [{"id": p0["file"], "admitted_by": submitter}])
    pending = {i: "pending" for i in range(net.n)}
    reached = round(time.monotonic() - t0, 1)
    res["payment_relay"] = {"nullifier": p0["nullifier"], "owed": owed, "reached_all_nodes_s": reached, "states": pending}
    say(f"  the payment, offered to node {submitter} only, was `pending` on all {net.n} nodes after {reached} s (relayed after admission)")

    # ---- mine it at the miner: the block carries it only if the miner's own pool received it
    rows = mine(net, miner, 1)
    if not rows or rows[0].get("degraded", True):
        raise Fail(f"the block that should carry the payment: {rows}")
    block = rows[0]
    settle = require_single_tip(net, "after the payment's block", timeout=a.settle, want=block["hash"])
    st = status_on_all(net, p0["file"])
    require_included_everywhere(st, block["height"], "this", net.n)
    require_counters_moved(city_before, counters_on_all(net, CITY), owed, "after the relayed payment")
    res["payment_included"] = {"height": block["height"], "hash": block["hash"], "all_nodes_settled_s": settle["seconds"]}
    say(f"  mined at node {miner} in block {block['height']}: all {net.n} nodes report the nullifier spent there, by THIS payment; city {CITY}'s counter moved by exactly owed={owed}")

    # ---- an award: signed under the LocalNet city key, offered to the SUBMITTER only, carried by a block the MINER makes
    need = blocks_to_epoch_start(agc_tip(net, miner)["height"])
    if need:
        rows = mine(net, miner, need)
        if len(rows) != need:
            raise Fail(f"agc_miner printed {len(rows)} of {need} walk blocks")
        require_single_tip(net, "the walk to an epoch start", timeout=a.settle, want=rows[-1]["hash"])
    tip = agc_tip(net, miner)
    base = require_awards_agree(awards_on_all(net), tip["height"], "before the relayed award")
    require_award_shape(base, "before the relayed award", live=0, releases=0)
    registered_epoch = (tip["height"] + 1) // EPOCH_LEN
    if registered_epoch < 1:
        raise Fail(f"the award would be registered in epoch {registered_epoch}: no entitlement has accrued")
    path = wdir / "award.json"
    r = item_accepted(pay("award", "--city", str(AWARD_CITY), "--total", str(AWARD_TOTAL), "--schedule", AWARD_SCHEDULE,
                          "--expiry-epoch", str(registered_epoch + AWARD_EXPIRY_EPOCHS), "--out", str(path),
                          "--node", grpc_of(net, submitter)), "the award offered to the submitter")
    # an item has no per-node read of the lane: wait a bounded time for the relay, then the block itself is the evidence
    time.sleep(a.item_wait)
    blk = mine_item_block(net, miner, a.settle, "the block that should carry the relayed award")
    t = require_awards_agree(awards_on_all(net), blk["height"], "after the relayed award")
    try:
        require_award_shape(t, "after the relayed award", live=1, releases=0, rows=1)
    except Fail as e:
        raise Fail(f"the award offered to node {submitter} did not reach node {miner}'s lane within {a.item_wait:.0f}s, so the block it mined "
                   f"does not carry it: {e}") from e
    res["award_included"] = {"height": blk["height"], "hash": blk["hash"], "commitment": r["commitment"], "table": t}
    say(f"  the award, offered to node {submitter} only, is in block {blk['height']} mined at node {miner}: live 1, the same table digest on all {net.n} nodes")

    res["agreement"] = agreement_at_every_height(net)
    require_healthy(net)
    res["legacy_tips_after"] = require_legacy_unmoved(net)
    say(f"  all {net.n} nodes agree at every height 0..{res['agreement']['tip_height']}; every engine healthy; negative control: {legacy_verdict(res['legacy_tips_after'])}")


# --------------------------------------------------------------------------------------------------------------
# relay-compact (Story 4.7, DW-517, DW-711, D-815 §2): compact relay on the live path, on ten processes.
# --------------------------------------------------------------------------------------------------------------
# REAL payments (`agc_pay`) are offered to ONE node and relayed (method 7) to every pool; a proof VARIANT of one of them (the same spend, another proof) is
# offered to a second node at once, so the pools can hold either; ONE node is restarted so its pool is empty (the cold case); then ONE block of all of them
# is mined at a node that did not receive them first, and every other node rebuilds it from the announcement (method 9, or the poll). Each node's log says,
# in `AGC_COMPACT_RELAY` lines, how it took the block: the method, the payments it took from its own pool, the ones fetched, the rounds and the bytes in.
# AGREEMENT and the shape of the cost only: loopback proves agreement, not propagation, and no figure here is a propagation time (that is Story 4.8's).
RC_LINE = re.compile(r"AGC_COMPACT_RELAY (.+)")


def rc_log_path(net: A.Net, i: int) -> Path:
    """Where node `i` writes its `info!` lines (the pane shows only what the node prints to the terminal)."""
    return Path(net.nodes[i]["dir"]) / "localnet" / "log" / "base_node" / "base_layer.log"


def rc_log_size(net: A.Net, i: int) -> int:
    log = rc_log_path(net, i)
    return log.stat().st_size if log.exists() else 0


def rc_node_log(net: A.Net, i: int, since: int) -> str:
    log = rc_log_path(net, i)
    return log.read_bytes()[since:].decode(errors="replace") if log.exists() else ""


def rc_scan_log(text: str) -> list[dict]:
    """The `AGC_COMPACT_RELAY` lines of a node's log, each as a dict (`method`, `height`, `outcome`, and the integer fields it carries)."""
    rows = []
    for m in RC_LINE.finditer(text):
        row: dict = {}
        for tok in m.group(1).split():
            if "=" in tok:
                k, v = tok.split("=", 1)
                row[k] = int(v) if v.isdigit() else v
        if "method" in row:
            rows.append(row)
    return rows


def rc_verdict(per_node: dict[int, list[dict]], height: int, payments: int, miner: int, cold: int | None, max_wire: int = WIRE_MAX) -> dict:
    """The leg's claims, from what each node's log says of the block at `height` (carrying `payments` payments, mined at `miner`; `cold` restarted with an empty pool):
    at least one node rebuilt it compactly; every node that did, took `payments` payments between its pool and the fetch, in at most ONE round, fetching no more
    than `payments` payments and no more bytes than `payments` x `max_wire`; the cold node, if it took the compact path, fetched ALL of them. Returns the
    per-node record. A node that took the block another way (a full push, a sync) is recorded and not judged here: agreement is judged by the tip."""
    record: dict[int, dict] = {}
    compact = 0
    for i, rows in sorted(per_node.items()):
        if i == miner:
            continue
        mine_ = [r for r in rows if r.get("height") == height and r.get("method") in (8, 9, "poll") and r.get("outcome", "rebuilt" if r.get("method") == "poll" else "") in ("rebuilt", "added")]
        if not mine_:
            record[i] = {"took": "other (no AGC_COMPACT_RELAY line for this block: a sync, or a push this log did not see)"}
            continue
        r = mine_[-1]
        record[i] = {"took": f"method {r['method']}", **{k: r[k] for k in ("payments", "from_pool", "fetched", "rounds", "bytes_in") if k in r}}
        if r["method"] == 8:
            continue
        compact += 1
        got = (r.get("from_pool", 0), r.get("fetched", 0))
        if sum(got) != payments or r.get("payments", payments) != payments:
            raise Fail(f"node {i} rebuilt block {height} from {got[0]} pooled and {got[1]} fetched payments, which is not the block's {payments}: {r}")
        if r.get("rounds", 0) > 1:
            raise Fail(f"node {i} needed {r['rounds']} fetch rounds for block {height}; compact relay makes at most one: {r}")
        if r.get("bytes_in", 0) > payments * max_wire:
            raise Fail(f"node {i} was sent {r['bytes_in']} B of payments for a block of {payments}; the budget is {payments} x {max_wire}: {r}")
        if i == cold and got[1] != payments:
            raise Fail(f"node {i}, restarted with an empty pool, fetched {got[1]} of the block's {payments} payments; a cold pool fetches them all: {r}")
    if compact == 0:
        raise Fail(f"no node took block {height} through compact relay (method 9 or the poll): the path is not live, or the logs were not read: {record}")
    return record


RC_FETCH_LINE = re.compile(r"AGC_FETCH_SERVED height=(\d+) asked=(\d+) not_in_block=(\d+)")


def rc_fetch_control(texts: dict[int, str], required: bool) -> dict:
    """Story 22.17's control: every fetch (method 6) the nodes served since the log offsets, the ids asked, and the ids the named block did NOT hold. An honest
    rebuild asks only for the announced block's ids, so a miss fails the leg. With `required` the leg also fails if no served fetch asked for an id (0 of 0 proves nothing)."""
    rows = [(i, int(m.group(2)), int(m.group(3))) for i, text in sorted(texts.items()) for m in RC_FETCH_LINE.finditer(text)]
    out = {"fetches_served": len(rows), "ids_asked": sum(r[1] for r in rows), "ids_not_in_block": sum(r[2] for r in rows), "served_by_nodes": sorted({r[0] for r in rows})}
    if out["ids_not_in_block"]:
        raise Fail(f"an honest run asked a fetch for ids the named block does not hold: {out}")
    if required and not out["ids_asked"]:
        raise Fail(f"--rc-fetch-control: no served fetch asked for an id, so the count of misses says nothing: {out}")
    return out


@ends_on_liveness("relay-compact")
def cmd_relay_compact(a: argparse.Namespace, net: A.Net, res: dict) -> None:
    if net.n < 3:
        raise Fail("relay-compact needs at least three nodes (a submitter, a miner that did not receive the payments first, and a cold node)")
    k = a.rc_payments
    if k < 3:
        raise Fail("--rc-payments must be at least 3")
    first = a.miner
    mined_at = (first + net.n // 2) % net.n
    cold = a.node if a.node is not None else next(i for i in reversed(range(net.n)) if i not in (first, mined_at))
    if cold in (first, mined_at):
        raise Fail(f"--node {cold} must be neither the submitter ({first}) nor the miner ({mined_at})")
    # Each payment is offered to a DIFFERENT node (a node's junk budget is kept per sender, so one node relaying three proofs to every peer is throttled); the
    # variant of wallet 0's payment goes to yet another. The miner and the cold node are neither.
    submitters = [i for i in [first] + [n for n in range(net.n) if n != first] if i not in (mined_at, cold)]
    if len(submitters) < k + 1:
        raise Fail(f"relay-compact needs {k + 3} nodes ({k} submitters, one for the variant, the miner and the cold node); this network has {net.n}")
    other_submit = submitters[k]
    if not PAY.exists():
        raise Fail(f"{PAY} is missing: build it (cd node && cargo build --release -p agc_node --bins --examples --features localnet-foundation-signer)")
    say(f"relay-compact: {k} real payments offered to nodes {submitters[:k]} (a proof variant of one to node {other_submit}), node {cold} restarted with an empty pool, ONE block mined at node {mined_at}; "
        f"every other node rebuilds it from the announcement. AGREEMENT only; loopback, never propagation")
    require_healthy(net)
    res["start"] = require_single_tip(net, "start", timeout=60)
    res["submitters"], res["miner"], res["cold"], res["variant_submitter"] = submitters[:k], mined_at, cold, other_submit
    stamp = time.strftime("%Y%m%dT%H%M%S")
    wdir = A.RUN / "wallets" / f"story-4-7-{stamp}"
    tag = "33" * 32
    wallets = [wdir / f"w{j}.agcw" for j in range(k)]
    sink = wdir / "sink.agcw"
    keys = [pay("new", "--wallet", str(w)) for w in wallets]
    pay("new", "--wallet", str(sink))

    # ---- fund every wallet from its own coinbases, then age them past an epoch boundary
    last_fund = 0
    for j, key in enumerate(keys):
        rows = mine(net, first, a.fund, coinbase=(key["pk"], tag))
        if len(rows) != a.fund:
            raise Fail(f"agc_miner printed {len(rows)} of {a.fund} funding blocks for wallet {j}")
        last_fund = rows[-1]["height"]
    tip = agc_tip(net, first)
    want_tip = filler_target(last_fund)
    if want_tip > tip["height"]:
        mine(net, first, want_tip - tip["height"])
    tip = require_single_tip(net, "after funding", timeout=a.settle)
    say(f"  {k} wallets funded (last funding block {last_fund}); tip {tip['height']}")

    # ---- one REAL payment per wallet; wallet 0's note is proved TWICE (the variant)
    built = []
    for j, w in enumerate(wallets):
        # one out-dir per wallet: `agc_pay build` names its files payment-<i>.agcpay, so a shared directory would overwrite one wallet's payment with the next's
        b = pay("build", "--wallet", str(w), "--to-wallet", str(sink), "--amount", str(100 * 10**9), "--city", str(CITY),
                "--kept-blocks", str(kept_blocks_of(net, first)), "--tip-height", str(tip["height"]), "--tip-hash", tip["hash"],
                "--out-dir", str(wdir / f"out{j}"), "--count", "2" if j == 0 else "1")
        built.append(b["payments"])
    p_a, p_b = built[0]
    if p_a["nullifier"] != p_b["nullifier"] or Path(p_a["file"]).read_bytes() == Path(p_b["file"]).read_bytes():
        raise Fail("the variant must be another proof of the SAME spend: one nullifier, different bytes")
    res["variant"] = {"nullifier": p_a["nullifier"], "ids": "two proofs of one spend (agc_pay build --count 2)"}

    # ---- offer them: the payments to `first`, the variant to another node at once (so some pools may hold it instead)
    for j in range(k):
        sub = pay("submit", "--payment", built[j][0]["file"], "--node", grpc_of(net, submitters[j]))
        if sub.get("result") != "accepted":
            raise Fail(f"node {submitters[j]} did not accept payment {j}: {sub}")
    vsub = pay("submit", "--payment", p_b["file"], "--node", grpc_of(net, other_submit))
    res["variant_offer"] = {"node": other_submit, "result": vsub.get("result"), "reason": vsub.get("reason")}
    # relayed to every pool (method 7): pending on the nodes that are not about to be restarted
    # Story 16.31 (L2): in the quiet window every non-variant payment is `pending` on every node within the relay's own retry arithmetic (liveness.l2_bound), not a typed wait.
    liveness_l2(net, "relay-compact", [{"id": built[j][0]["file"], "admitted_by": submitters[j]} for j in range(1, k)])
    say(f"  the {k - 1} non-variant payments are pending on every node; the variant was offered to node {other_submit}: {vsub.get('result')}")

    # ---- the cold case: one node restarts and so has an EMPTY pool (a pool is memory)
    pid = A.kill_node(net, cold)
    time.sleep(1)
    A.start_node(net, cold)
    t0 = time.monotonic()
    while time.monotonic() - t0 < a.rejoin_timeout and not agc_tip(net, cold):
        time.sleep(1)
    require_single_tip(net, f"node {cold} restarted", timeout=a.rejoin_timeout)
    say(f"  node {cold} (pid {pid}) restarted: its pool is empty")
    sizes = {i: rc_log_size(net, i) for i in range(net.n)}
    # Story 22.17: with --rc-fetch-control the cold node is DOWN while the block is mined, so no push reaches it: it takes the block by the poll, with an empty
    # pool, and must ask for the payments through the fetch (method 6). Without it every node may take the block by method 9, which never calls the fetch.
    if a.rc_fetch_control:
        A.kill_node(net, cold)
        say(f"  node {cold} stopped before the block is mined (--rc-fetch-control)")

    # ---- ONE block of all of them, at a node that did not receive them first
    rows = mine(net, mined_at, 1)
    if not rows or rows[0].get("degraded", True):
        raise Fail(f"the block that should carry the payments: {rows}")
    block = rows[0]
    if a.rc_fetch_control:
        time.sleep(a.rc_fetch_control_wait)
        A.start_node(net, cold)
        t0 = time.monotonic()
        while time.monotonic() - t0 < a.rejoin_timeout and not agc_tip(net, cold):
            time.sleep(1)
    settle = require_single_tip(net, "after the block", timeout=a.rejoin_timeout if a.rc_fetch_control else a.settle, want=block["hash"])
    hashes = {i: hash_at(net, i, block["height"]) for i in range(net.n)}
    if set(hashes.values()) != {block["hash"]}:
        raise Fail(f"the nodes hold different blocks at height {block['height']}: {hashes}")
    included = 0
    for j in range(1, k):
        st = status_on_all(net, built[j][0]["file"])
        require_included_everywhere(st, block["height"], "this", net.n)
        included += 1
    st0 = status_on_all(net, p_a["file"])
    in_block = k  # k payments: the k-1 plain ones and the variant's spend (whichever proof the miner held)
    res["block"] = {"height": block["height"], "hash": block["hash"], "payments": in_block, "all_nodes_settled_s": settle["seconds"]}
    say(f"  block {block['height']} carries {in_block} payments, mined at node {mined_at}; all {net.n} nodes hold it")

    # ---- what each node's log says of how it took the block
    time.sleep(2)
    per_node = {i: rc_scan_log(rc_node_log(net, i, sizes[i])) for i in range(net.n)}
    record = rc_verdict(per_node, block["height"], in_block, mined_at, cold)
    res["per_node"] = {str(i): v for i, v in record.items()}
    for i, v in sorted(record.items()):
        say(f"    node {i}: {v}")
    if a.rc_fetch_control and record[cold]["took"] != "method poll":
        raise Fail(f"--rc-fetch-control: node {cold} did not take the block by the poll and its fetch: {record[cold]}")
    res["fetch_control"] = rc_fetch_control({i: rc_node_log(net, i, sizes[i]) for i in range(net.n)}, a.rc_fetch_control)
    say(f"  fetch control (Story 22.17): {res['fetch_control']}")
    res["variant_held"] = {"spend_included": st0[0]["state"]}
    res["note"] = "loopback proves agreement, not propagation: no figure here is a propagation time (Story 4.8 measures)"
    res["agreement"] = agreement_at_every_height(net)
    require_healthy(net)
    res["legacy_tips_after"] = require_legacy_unmoved(net)
    say(f"  all {net.n} nodes agree at every height 0..{res['agreement']['tip_height']}; every engine healthy")


# --------------------------------------------------------------------------------------------------------------
# sync-pieces (Story 16.25, D-815 §3, DW-553): a block above ONE message crosses the network through `t/agcsync/2`. Wrapper: sync_pieces_e2e.sh.
#
# The network must be built WITH the `localnet-small-sync-message` feature (up.sh --build with it on agc_node, agc_miner and the agc_pay example) AND started with
# AGC_LOCALNET_ONE_MESSAGE_LIMIT=1100 AGC_LOCALNET_PIECE_BYTES=512 (Story 4.8, D-826 §1 (i): the feature alone is inert; up.sh carries both into start.sh): a
# node then calls "one message" 1,100 bytes of a block's protobuf form and a piece 512 bytes, so a block carrying ONE
# real payment (a few hundred bytes of Monero proof of work and a coinbase, plus ~800 B) is more than one message, while a block with the coinbase alone is not.
# No block above 6 MiB exists before a median of about 2.8 MiB (Story 16.16), so this leg proves the PATH, never a 6 MiB block: loopback proves AGREEMENT,
# not propagation, and nothing here claims a real 6 MiB block crossed.
#   --sp-leg pieces   (default)  one node is killed; the miner funds a wallet, mines ONE block carrying a real payment (above one message) and more; the node is
#                                restarted and must reach the tip THROUGH `t/agcsync/2` (its log names the path) with all nodes agreeing at every height.
#   --sp-leg v1-only             every node but the victim is restarted with AGC_LOCALNET_NO_PIECES_SERVICE=1 (they register version 2 and answer `unsupported_method`,
#                                the peer WITHOUT it); the victim syncs every block that FITS and stops below the one that does not, naming "cannot serve ... in one
#                                message", with no ban of its peers and a healthy engine.
# --------------------------------------------------------------------------------------------------------------
SP_PIECES = re.compile(r"block (\d+) \((\d+) bytes\) taken in pieces through t/agcsync/2")
SP_TOO_LARGE = re.compile(r"cannot serve block (\d+) in one message")
SP_BANNED = re.compile(r"banned for [a-z_]*ban_period")
SP_MARKER = "AGC-LOCALNET-SMALL-SYNC-MESSAGE-v1-NOT-FOR-RELEASE"


def sp_scan_log(text: str) -> dict:
    """What a node's log says of the two paths: the heights it took in pieces, the heights a peer could not serve in one message, and any ban line."""
    return {"pieces": sorted({int(m.group(1)) for m in SP_PIECES.finditer(text)}),
            "pieces_bytes": {int(m.group(1)): int(m.group(2)) for m in SP_PIECES.finditer(text)},
            "too_large": sorted({int(m.group(1)) for m in SP_TOO_LARGE.finditer(text)}),
            "bans": SP_BANNED.findall(text)}


def sp_verdict_pieces(scan: dict, payment_height: int, tip: int) -> None:
    """The `pieces` leg's claim: the restarted node took the payment's block (and no other it could not have fit) in pieces and reached the tip."""
    if payment_height not in scan["pieces"]:
        raise Fail(f"the restarted node's log does not say it took block {payment_height} (the one carrying the payment) in pieces through t/agcsync/2; "
                   f"it took {scan['pieces']} that way: either the block fit one message (lower AGC_LOCALNET_ONE_MESSAGE_LIMIT) or the new path was not used")
    if scan["too_large"] and not scan["pieces"]:
        raise Fail(f"a peer said block(s) {scan['too_large']} were too large for one message and none was taken in pieces")
    if any(h > tip for h in scan["pieces"]):
        raise Fail(f"blocks above the tip {tip} were taken in pieces: {scan['pieces']}")


def sp_verdict_v1_only(scan: dict, payment_height: int, victim_tip: int) -> None:
    """The `v1-only` leg's claim: every block that fits was taken, the one that does not was reported as unservable, and nobody was banned for it."""
    if scan["pieces"]:
        raise Fail(f"a node whose peers offer no version 2 took blocks {scan['pieces']} in pieces: the peers were not v1-only (start them with AGC_LOCALNET_NO_PIECES_SERVICE=1)")
    if payment_height not in scan["too_large"]:
        raise Fail(f"the victim's log does not name block {payment_height} (the one carrying the payment) as unservable in one message; it names {scan['too_large']}")
    if victim_tip != payment_height - 1:
        raise Fail(f"the victim is at {victim_tip}: it should hold every block that fits (up to {payment_height - 1}) and stop at the one that does not")
    if scan["bans"]:
        raise Fail(f"a peer was banned for a block it could not serve in one message (it is nobody's fault): {scan['bans']}")


def sp_node_log(net: A.Net, i: int, since: int) -> str:
    log = Path(A.RUN) / "logs" / f"{net.nodes[i]['window']}.pane.log"
    return log.read_bytes()[since:].decode(errors="replace") if log.exists() else ""


def sp_log_size(net: A.Net, i: int) -> int:
    log = Path(A.RUN) / "logs" / f"{net.nodes[i]['window']}.pane.log"
    return log.stat().st_size if log.exists() else 0


@ends_on_liveness("sync-pieces")
def cmd_sync_pieces(a: argparse.Namespace, net: A.Net, res: dict) -> None:
    leg = a.sp_leg
    if leg not in ("pieces", "v1-only"):
        raise Fail(f"--sp-leg {leg!r}: one of pieces, v1-only")
    if net.n < 3:
        raise Fail("sync-pieces needs at least three nodes (a miner, a victim and a bystander)")
    victim = a.node if a.node is not None else net.n - 1
    miner = a.miner if a.miner != victim else (victim + 1) % net.n
    if not 0 <= victim < net.n:
        raise Fail(f"--node {victim} is not a node of this {net.n}-node network")
    say(f"sync-pieces ({leg}): node {victim} is stopped while node {miner} mines ONE block with a real payment (above one message on a localnet-small-sync-message build); "
        f"node {victim} is restarted and syncs. AGREEMENT only; loopback, never propagation, never a 6 MiB block")
    require_healthy(net)
    res["start"] = require_single_tip(net, "start", timeout=60)
    res["leg"], res["victim"], res["miner"] = leg, victim, miner
    pay_bin_ok = PAY.exists()
    if not pay_bin_ok:
        raise Fail(f"{PAY} is missing: build it WITH the feature (cd node && cargo build --release -p agc_node --bins --examples --features localnet-small-sync-message,localnet-foundation-signer)")
    stamp = time.strftime("%Y%m%dT%H%M%S")
    wdir = A.RUN / "wallets" / f"story-16-25-{stamp}"
    wa, wb = wdir / "a.agcw", wdir / "b.agcw"
    ka, _kb = pay("new", "--wallet", str(wa)), pay("new", "--wallet", str(wb))
    tag = "33" * 32

    # ---- the victim goes down (and, in the v1-only leg, every other node comes back WITHOUT version 2)
    pid = A.kill_node(net, victim)
    say(f"  node {victim} (pid {pid}) stopped")
    rest = [i for i in range(net.n) if i != victim]
    if leg == "v1-only":
        for i in rest:
            A.kill_node(net, i)
        time.sleep(1)
        for i in rest:
            A.start_node(net, i, env={"AGC_LOCALNET_NO_PIECES_SERVICE": "1"})
        t0 = time.monotonic()
        while time.monotonic() - t0 < a.rejoin_timeout and not all(agc_tip(net, i) for i in rest):
            time.sleep(1)
        require_single_tip(net, "the nodes restarted without version 2", rest, timeout=a.rejoin_timeout)
        say(f"  the {len(rest)} other nodes were restarted with AGC_LOCALNET_NO_PIECES_SERVICE=1 (they answer `unsupported_method` for t/agcsync/2)")

    # ---- fund A, age it, build one REAL payment, mine it into ONE block
    fund = mine(net, miner, a.fund, coinbase=(ka["pk"], tag))
    if len(fund) != a.fund:
        raise Fail(f"agc_miner printed {len(fund)} of {a.fund} funding blocks")
    tip = agc_tip(net, miner)
    want_tip = filler_target(fund[-1]["height"])
    if want_tip > tip["height"]:
        mine(net, miner, want_tip - tip["height"])
    tip = require_single_tip(net, "after funding", rest, timeout=a.settle)
    built = pay("build", "--wallet", str(wa), "--to-wallet", str(wb), "--amount", str(100 * 10**9), "--city", str(CITY),
                "--kept-blocks", str(kept_blocks_of(net, miner)), "--tip-height", str(tip["height"]), "--tip-hash", tip["hash"],
                "--out-dir", str(wdir), "--count", "1")
    p0 = built["payments"][0]
    sub = pay("submit", "--payment", p0["file"], "--node", grpc_of(net, miner))
    if sub.get("result") != "accepted":
        raise Fail(f"node {miner} did not accept a real payment: {sub}")
    rows = mine(net, miner, 1)
    if not rows or rows[0].get("degraded", True):
        raise Fail(f"the block that should carry the payment: {rows}")
    block = rows[0]
    pay_h = block["height"]
    more = mine(net, miner, a.sp_after)
    require_single_tip(net, "the survivors", rest, timeout=a.settle, want=(more[-1]["hash"] if more else block["hash"]))
    final = agc_tip(net, miner)
    res["payment_block"] = {"height": pay_h, "hash": block["hash"], "mined_after": len(more), "tip": final["height"]}
    say(f"  block {pay_h} carries the payment; {len(more)} more were mined; the survivors are at {final['height']}")

    # ---- the victim comes back and syncs
    log_before = sp_log_size(net, victim)
    A.start_node(net, victim)
    t0 = time.monotonic()
    first = None
    while time.monotonic() - t0 < a.rejoin_timeout:
        first = agc_tip(net, victim)
        if first:
            break
        time.sleep(0.5)
    if not first:
        raise Fail(f"node {victim} did not answer within {a.rejoin_timeout:.0f}s of its restart (tmux attach -r -t {net.session}:{net.nodes[victim]['window']})")
    if leg == "pieces":
        fin = require_single_tip(net, "after the victim synced through the pieces", timeout=a.sync_timeout)
        scan = sp_scan_log(sp_node_log(net, victim, log_before))
        res["victim_log"] = scan
        sp_verdict_pieces(scan, pay_h, fin["height"])
        require_healthy(net)
        res["agreement"] = agreement_at_every_height(net)
        res["settled_tip"] = {"height": fin["height"], "hash": fin["hash"]}
        st = pay("status", "--payment", p0["file"], "--node", grpc_of(net, victim))
        if st.get("state") != "included":
            raise Fail(f"the victim reports the payment {st}, not included")
        say(f"  node {victim} took block(s) {scan['pieces']} in pieces through t/agcsync/2 and reached the tip {fin['height']}; {res['agreement']['headers_compared']} hashes compared, all equal; "
            f"the payment is included there")
    else:
        deadline = time.monotonic() + a.sync_timeout
        scan = {}
        while time.monotonic() < deadline:
            scan = sp_scan_log(sp_node_log(net, victim, log_before))
            tipv = agc_tip(net, victim)
            if tipv and tipv["height"] >= pay_h - 1 and pay_h in scan["too_large"]:
                break
            time.sleep(2)
        tipv = settled_health(net, victim)
        if tipv is None:
            raise Fail(f"node {victim} stopped answering while its health settled")
        res["victim_log"] = scan
        res["victim_tip"] = tipv
        sp_verdict_v1_only(scan, pay_h, tipv["height"])
        if tipv["health"] != "healthy":
            raise Fail(f"node {victim} is {tipv['health']}: a block it cannot fetch must leave it healthy and behind")
        say(f"  node {victim} holds every block up to {tipv['height']} and reported block {pay_h} as unservable in one message; no ban; healthy (the next poll asks another peer)")
    res["legacy_tips_after"] = require_legacy_unmoved(net)


# --------------------------------------------------------------------------------------------------------------
# mvp (Story 6.0): ALL FOUR mechanisms end to end on the ten-node network, checked against reference/phase1-math replayed over
# the scenario's own inputs. The MVP's acceptance test. AGREEMENT and ARITHMETIC are the claim: never proof of work (difficulty 1),
# never propagation (loopback), never scale, and never an audit (I-9). See docs/operations/mvp-acceptance.md.
# --------------------------------------------------------------------------------------------------------------
PHASE1_MATH = A.ROOT / "reference" / "phase1-math"
ROSTER_CSV = A.ROOT / "Resources" / "city-zone-roster.csv"
# `SignedAward::MIN_WIRE` (node/base_layer/core/src/blocks/agc_block/items.rs): 32 + 4 + 16 + 4 + 32 + 1 + CITY_SIGNATURE_BYTES, the award with no checkpoint
# and no schedule; each checkpoint adds 2 B. Since Story 23.3 (D-844) a city's signature is hybrid, 64 + 7,856 = 7,920 B (it was 64 B, and the award 153 B).
# `test_agc_live.py` re-derives this from the Rust sources, so it cannot drift.
AWARD_MIN_WIRE = 32 + 4 + 16 + 4 + 32 + 1 + 7_920
FEE_PRICE = 894                  # FEE_PRICE_PER_BYTE (phase1_math); the replay carries its own copy, this one only prices the wires the harness sees
MVP_PAYMENT_AMOUNT = 100 * COIN
MVP_FOUNDATION_PAYMENTS = [      # (amount, purpose): the purpose names THE WORK, never a person (D-68, I-2)
    (5_000 * COIN, "Lagos translation of the wallet guide"),
    (2_500 * COIN, "Nairobi workshop teaching shopkeepers to accept AGC"),
]
MVP_AWARDS_PER_CITY_PER_BLOCK, = LV.need(K, "MAX_AWARDS_PER_CITY_PER_BLOCK")   # docs/mechanisms.md §2 (D-816), read from the node: the harness must never register more in one block
MVP_AWARDS_HEIGHT = 20            # the first epoch-2 block: awards w and x (DW-968: two, not three)
MVP_THIRD_AWARD_HEIGHT = MVP_AWARDS_HEIGHT + 1   # the "expiring" award, alone, still in epoch 2
MVP_EDGE_HEIGHT = MVP_THIRD_AWARD_HEIGHT + 1     # the cap probe, the edge award and the two first syncs (all later heights, from 29 on, are unchanged)
MVP_SPILL_EPOCH = 3              # the epoch in which the award city is spilled to AND pays out
MVP_TAG = "33" * 32
MVP_YEAR_EPOCH = 12


def load_zones() -> list[str]:
    """The zone ("Z1".."Z5") of every roster city, in file order: the city id is the row index (the roster is frozen at genesis)."""
    import csv
    with open(ROSTER_CSV, encoding="utf-8", newline="") as f:
        zones = [row["zone"] for row in csv.DictReader(f)]
    if len(zones) != ROSTER_LEN:
        raise Fail(f"{ROSTER_CSV} holds {len(zones)} cities, not {ROSTER_LEN}")
    return zones


def load_amounts() -> list[int]:
    """Every roster city's own frozen genesis amount, whole AGC a year (`agc_per_year`), in file order (Story 1.24, D-809 item 7: since the 9 %
    country cap a city's amount is no longer its zone's, so a scenario that needs a Z5 city at exactly 4,000 AGC picks an uncapped one)."""
    import csv
    with open(ROSTER_CSV, encoding="utf-8", newline="") as f:
        amounts = [int(row["agc_per_year"]) for row in csv.DictReader(f)]
    if len(amounts) != ROSTER_LEN:
        raise Fail(f"{ROSTER_CSV} holds {len(amounts)} cities, not {ROSTER_LEN}")
    return amounts


def k_stepwise(n: int) -> int:
    """k(n) by the consensus definition (one multiply-and-floor at 995/1000 per epoch, scale 2^64): an INDEPENDENT Python copy, used
    only to cross-check what the wallet reports as a note's true value; never a consensus path."""
    f = 1 << 64
    for _ in range(n):
        if f == 0:
            break
        f = f * 995 // 1000
    return f


def true_value_of(amount: int, age: int) -> tuple[int, int]:
    """(true value, owed) of a note of `amount` held `age` epochs: owed is the MINIMUM integer with owed*2^64 >= amount*(2^64 - k)."""
    deficit = (1 << 64) - k_stepwise(age)
    owed_ = -(-(amount * deficit) // (1 << 64))
    return amount - owed_, owed_


class Replay:
    """The scenario's inputs, recorded as the harness does them, in the line format `reference/phase1-math`'s `mvp_replay` reads. The
    expected state is whatever THAT binary (the crate's own arithmetic) prints for them: the check is against the model, never against
    another node."""

    def __init__(self, epoch_len: int, depth: int):
        self.lines = [f"epoch_blocks {epoch_len}", f"first_release_depth {depth}"]
        self.epoch_len = epoch_len
        self._built = False

    def add(self, line: str) -> None:
        self.lines.append(line)

    def refuse(self, height: int, line: str) -> None:
        """An item the NODE refused at the block of `height` (the tip + 1): the model must refuse it too (it exits non-zero if it would not).
        Never at an epoch's first height: the model would settle a boundary the node has not applied yet."""
        if height % self.epoch_len == 0:
            raise Fail(f"harness error: a refusal recorded at height {height}, an epoch boundary")
        self.lines.append(f"refuse at {height} {line}")

    def _build(self) -> None:
        if self._built:
            return
        r = subprocess.run(["cargo", "build", "--quiet", "--release", "--locked", "--manifest-path", str(PHASE1_MATH / "Cargo.toml"), "--bin", "mvp_replay"],
                           capture_output=True, text=True, timeout=900)
        if r.returncode != 0:
            raise Fail(f"cannot build reference/phase1-math's mvp_replay: {r.stderr.strip()[-400:]}")
        self._built = True

    def _run(self, extra: list[str]) -> list[str]:
        self._build()
        path = Path(A.RUN) / "mvp-replay-events.txt"
        path.write_text("\n".join(self.lines + extra) + "\n")
        r = subprocess.run(["cargo", "run", "--quiet", "--release", "--locked", "--manifest-path", str(PHASE1_MATH / "Cargo.toml"), "--bin", "mvp_replay", "--", str(path)],
                           capture_output=True, text=True, timeout=600)
        if r.returncode != 0:
            raise Fail(f"the model replay refused the scenario's inputs: {r.stderr.strip()[-600:]}")
        return r.stdout.splitlines()

    def state(self, end_height: int) -> dict:
        out = self._run([f"end {end_height}"])
        st: dict = {"counter": {}, "treasury": {}, "award": {}, "refused": []}
        for line in out:
            t = line.split(" ")
            if t[0] == "counter":
                st["counter"][int(t[1])] = (int(t[2]), int(t[3]))
            elif t[0] == "treasury":
                st["treasury"][int(t[1])] = tuple(int(x) for x in t[2:5])
            elif t[0] == "award":
                st["award"][t[1]] = {"city": int(t[2]), "total": int(t[3]), "progress_bps": int(t[4]), "released": int(t[5]), "settled": t[6] == "true"}
            elif t[0] == "foundation":
                st["foundation"] = {"balance": int(t[1]), "issuance": int(t[2]), "paid": int(t[3])}
            elif t[0] == "pruned":
                st["pruned"] = [x for x in (t[1].split(",") if len(t) > 1 else []) if x]
            elif t[0] == "refused":
                st["refused"].append(line)
            elif t[0] in ("spilled", "paid_out", "owed_total", "city_minted_total", "refusals_confirmed", "settled_epoch"):
                st[t[0]] = int(t[1])
        for k in ("foundation", "spilled", "paid_out", "owed_total", "city_minted_total", "refusals_confirmed", "settled_epoch"):
            if k not in st:
                raise Fail(f"the model replay printed no {k!r} line")
        return st

    def probe(self, city: int, height: int, wire: int) -> int:
        out = self._run([f"probe {city} {height} {wire}"])
        for line in out:
            if line.startswith(f"probe {city} "):
                return int(line.split(" ")[2])
        raise Fail("the model replay printed no probe line")


def require_one_of_one_signer(net: A.Net, what: str) -> None:
    """Story 16.7: `agc_pay foundation-pay` and `term-decide` make ONE signature with the published 1-of-1 key. A node binary built for the 2-of-3 test set
    (`AGC_FOUNDATION_MULTISIG=1 up.sh --build`) refuses that alone (`ThresholdNotMet`), which would look like a mystery failure an hour in: say so at the start."""
    node_bin = Path((net.cfg.get("build") or {}).get("agc_node_bin") or str(A.ROOT / "node/target/release/agc_node"))
    if all(seed in node_bin.read_bytes() for seed in FOUNDATION_SEEDS[1:]):
        raise Fail(f"{what} signs with the 1-of-1 published Foundation key, and {node_bin} carries the 2-of-3 test set (localnet-foundation-multisig), which refuses one "
                   f"signature. Rebuild the 1-of-1 binaries with plain `testnet/scripts/up.sh --build` (the `authority-sign` leg is the one that runs under the 2-of-3 build)")


def mvp_agc_pay_signer_check(net: A.Net) -> None:
    """The Foundation leg needs an `agc_pay` built with the LocalNet signer feature. Say so at the start, not an hour in."""
    require_one_of_one_signer(net, "the Foundation-payment leg")
    try:
        pay("foundation-pay", "--seq", "0", "--amount", str(COIN), "--to-pk", "00" * 31 + "01", "--purpose", "build check",
            "--expiry-height", "10000")  # Story 17.19: required without --node
    except Fail as e:
        raise Fail("the Foundation-payment leg needs an agc_pay built WITH the localnet-foundation-signer feature "
                   "(cd node && cargo build --release --locked -p agc_node --bins --examples --features localnet-foundation-signer): " + str(e)) from e


# DW-970: `agc_pay counters` reads cities ONE gRPC call at a time (about 10 a second measured), so all 28,414 on a node in one process took about 47 minutes, over
# pay()'s 900 s. The full read is kept (every counter on every node is diffed at the end) but cut into chunks, several chunks per node at once, every node at once.
COUNTER_CHUNK = ROSTER_LEN        # DW-970 real fix: `agc_pay counters` makes ONE paged read (1,000 cities a page) and slices, so one process per node reads every city
COUNTER_RATE_FLOOR = 5.0         # cities a second the chunk timeout assumes of one process (measured about 10; half of it is the margin)
COUNTER_PARALLEL_PER_NODE = 1    # one read per node; the node bounds concurrent status calls at 8


def counter_chunk_timeout(size: int) -> int:
    """Seconds one chunk of `size` cities may take: the size at the stated rate floor, plus 120 s of start-up and load margin."""
    return math.ceil(size / COUNTER_RATE_FLOOR) + 120


def counter_chunks(total: int = ROSTER_LEN, size: int = COUNTER_CHUNK) -> list[tuple[int, int]]:
    """[from, to) ranges that tile 0..total exactly."""
    return [(lo, min(lo + size, total)) for lo in range(0, total, size)]


def all_city_counters(net: A.Net, nodes: list[int]) -> dict[int, dict[int, tuple[int, int]]]:
    """Every roster city's (demurrage_in, outflow) on each of `nodes`: all ROSTER_LEN cities on every node, read in chunks of COUNTER_CHUNK, up to
    COUNTER_PARALLEL_PER_NODE chunks at once per node and every node at once (DW-970). Each chunk has a timeout derived from its size."""
    chunks = counter_chunks()

    def read(job: tuple[int, tuple[int, int]]) -> tuple[int, dict]:
        i, (lo, hi) = job
        args = ("counters", "--node", grpc_of(net, i), "--from", str(lo), "--to", str(hi))
        for attempt in (0, 1):
            try:
                return i, pay(*args, timeout=counter_chunk_timeout(hi - lo))
            except Fail as e:
                if attempt or "busy" not in str(e).lower():      # one retry, and only for the node's own 'busy reading' refusal
                    raise
                time.sleep(2)
        raise AssertionError("unreachable")

    jobs = [(i, c) for c in chunks for i in nodes]      # chunk-major: every node advances together
    out: dict[int, dict[int, tuple[int, int]]] = {i: {} for i in nodes}
    read_n = {i: 0 for i in nodes}
    with cf.ThreadPoolExecutor(max_workers=len(nodes) * COUNTER_PARALLEL_PER_NODE) as ex:
        for i, r in ex.map(read, jobs):
            read_n[i] += int(r.get("read", 0))
            out[i].update({int(c): (int(v[0]), int(v[1])) for c, v in r["cities"].items()})
    for i in nodes:
        if read_n[i] != ROSTER_LEN:
            raise Fail(f"node {i}: `agc_pay counters` read {read_n[i]} cities, not all {ROSTER_LEN}")
    return out


def foundation_pay_item(net: A.Net, seq: int, amount: int, to_pk: str, purpose: str, node: int | None) -> dict:
    args = ["foundation-pay", "--seq", str(seq), "--amount", str(amount), "--to-pk", to_pk, "--purpose", purpose]
    if node is not None:
        args += ["--node", grpc_of(net, node)]
    return pay(*args)


# --------------------------------------------------------------------------------------------------------------
# Story 16.32 (D-823): `--scale production`. The harness has run small and fast, and the bugs appeared at real size (DW-969 at depth 1,440; DW-970 at 28,414
# city counters on ten nodes; a node without RandomX JIT was never run). Production mode refuses unless the network has the width preset AND a slow node, and
# its figures come from the node (`--print-constants`), never from a literal here.
# --------------------------------------------------------------------------------------------------------------
PRODUCTION_LEGS = ("prune", "mvp", "relay-compact", "sync-pieces", "payment")     # the legs that must pass in production mode; a test fails if one lacks the option
WIDTH_PRESET_MARKER = "AGC-LOCALNET-WIDTH-PRESET-v1-NOT-FOR-RELEASE"             # the same string as lib.sh's: compiled only under `localnet-width-preset`
PRODUCTION_SCOPE = ("production scale on a PRESET LocalNet: a prefilled chain (transport and verify only; the width rule was not exercised), loopback, one host; "
                    "the slow node's slowdown factor is [ESTIMATE] until a real slow board is run")


def production_requirements(cfg: dict, binary: Path | None = None) -> list[dict]:
    """The slow-node rows of a network's testnet.json, or a Fail naming EVERYTHING production mode needs that the network lacks (before any leg starts)."""
    missing = []
    has_feature = cfg.get("width_preset_binary") == "on"
    if not has_feature and binary is not None and Path(binary).exists():
        has_feature = Path(binary).is_file() and WIDTH_PRESET_MARKER.encode() in Path(binary).read_bytes()
    if not has_feature:
        missing.append("the agc_node binary was built without the `localnet-width-preset` feature (cargo build --release -p agc_node --bins --features localnet-width-preset)")
    if not cfg.get("width_preset"):
        missing.append("the network was not started with the width preset (AGC_LOCALNET_WIDTH_PRESET=1 testnet/scripts/up.sh ...)")
    slow = list(cfg.get("slow_nodes") or [])
    if not slow:
        missing.append("the network has no slow node (testnet/scripts/up.sh --slow-node N: RandomX without JIT and a CPU limit)")
    if missing:
        raise Fail("--scale production refused, it needs: " + "; ".join(missing))
    return slow


def production_figures(consts: dict[str, int]) -> dict:
    """The figures production mode runs at, derived from the node's own numbers: every city counter, the rewind depth, the prune leg's tip and the counter
    read's timeout. Nothing here is typed."""
    city, rewind, window = LV.need(consts, "CITY_COUNT", "MAX_REWIND_DEPTH", "ROOT_WINDOW_LEN")
    retention = window + rewind
    target = retention + 100                  # tip >= retention: the floor is tip - rewind, so every pruned node holds exactly `rewind` whole blocks above it
    return {"cities_read_per_node": city, "max_rewind_depth": rewind, "root_window_len": window, "retention": retention, "prune_target": target,
            "whole_blocks_above_floor": rewind if target >= retention else 0, "wiped_node_headers_to_check": target,
            "counter_chunk_timeout_s": counter_chunk_timeout(city)}


PRODUCTION_BOUNDS_FILE = A.ROOT / "testnet" / "results" / "story-16-32" / "bounds.json"
PRODUCTION_L3_BOUND = "wiped_sync_s_production_slow_node"


def production_l3_bound(a: argparse.Namespace) -> dict:
    """The L3 bound a production prune run is judged against: 3x the slowest of the recorded production runs of the slow node (its own record file), never the fast
    profile's. Empty (the default bound) at default scale."""
    if getattr(a, "scale", "default") != "production":
        return {}
    return {"bound_name": PRODUCTION_L3_BOUND, "bounds_path": PRODUCTION_BOUNDS_FILE}


def apply_production(a: argparse.Namespace, net: A.Net, res: dict, consts: dict[str, int] | None = None, binary: Path | None = None) -> None:
    """Refuse or arm production mode for this run: the leg must be one of PRODUCTION_LEGS, the network must carry the preset and a slow node, the quick
    counter read is refused, the wiped or restarted node defaults to the slow node, and the result records the scale, the slow node, its flags and its limit."""
    if a.cmd not in PRODUCTION_LEGS:
        raise Fail(f"--scale production is for the legs {', '.join(PRODUCTION_LEGS)}; `{a.cmd}` has no production mode")
    slow = production_requirements(net.cfg, binary if binary is not None else Path(net.cfg.get("build", {}).get("agc_node_bin") or ""))
    figs = production_figures(consts if consts is not None else K)
    if getattr(a, "quick", False):
        raise Fail("--scale production reads every city counter on every node; --quick reads two nodes' first and last and cannot run in production mode")
    slow_idx = [int(r["i"]) for r in slow]
    if getattr(a, "node", None) is None:
        pick = [i for i in slow_idx if i != a.miner]
        if not pick:
            raise Fail(f"the only slow node is the miner ({a.miner}); production mode wipes or restarts the slow node, so name another miner (--miner)")
        a.node = pick[0]
    elif a.node not in slow_idx:
        raise Fail(f"--node {a.node} is not a slow node ({slow_idx}): production mode runs its wipe or restart on the slow profile")
    if a.cmd == "prune":
        if a.target is None or a.target < figs["prune_target"]:
            a.target = figs["prune_target"]
    res["scale"] = "production"
    res["production"] = {**figs, "slow_nodes": slow, "victim_node": getattr(a, "node", None), "width_preset": True, "scope": PRODUCTION_SCOPE,
                         "block_fill": "the preset's allowance is armed (a block may be up to 2^25 B); blocks are filled only by what the leg itself offers, never up to the allowance"}
    say(f"production scale: {figs['cities_read_per_node']} city counters on every node, rewind depth {figs['max_rewind_depth']}, slow node(s) {slow_idx} "
        f"({slow[0].get('cpu_limit')}, RandomX flags {slow[0].get('randomx_flags')}); [ESTIMATE] slowdown")


@ends_on_liveness("mvp")
def cmd_mvp(a: argparse.Namespace, net: A.Net, res: dict) -> None:
    global MVP_MINE_COINBASE
    quick = a.quick
    if net.n < 1:
        raise Fail("mvp needs a network")
    if not quick and net.n < 4:
        raise Fail("the full mvp scenario partitions the network into two halves: it needs at least four nodes (use --quick for a smaller network)")
    miner = a.miner
    submitter = (miner + net.n // 2) % net.n
    second = submitter
    if submitter == miner:
        say("  NOTE: a one-node network: the Foundation payment is submitted to the node that mines, so no relay is exercised (the full run has ten nodes)")
    say(f"mvp: ALL FOUR mechanisms on {net.n} nodes, epoch {EPOCH_LEN} blocks by configuration{' (QUICK: no partition, no year boundary)' if quick else ''}; "
        f"checked against reference/phase1-math replayed over the same inputs. AGREEMENT and ARITHMETIC only: no proof of work, no propagation, no audit")
    require_epoch_constants()
    res["epoch_constant_unchanged"] = {"mainnet": 43_200, "testnet": 1_440, "localnet": EPOCH_LEN}
    res["quick"] = quick
    mvp_agc_pay_signer_check(net)
    perm = load_permutation()
    table = foundation_table(perm, 200)
    zones = load_zones()
    require_healthy(net)
    tip = require_single_tip(net, "start", timeout=60)
    if tip["height"] != 0:
        raise Fail(f"the scenario starts from a clean genesis: the network is at height {tip['height']}, not 0 (down.sh, then up.sh)")
    f0 = settled_everywhere(net, 0, tip["hash"])
    require_foundation_model(f0, table[0], None, "genesis")
    signers = f0["signers"]
    if not signers or f0.get("threshold") != 1 or len(signers) != 1:
        raise Fail(f"LocalNet's Foundation is a 1-of-1 signer set; the nodes report {signers} threshold {f0.get('threshold')}")
    res["genesis"] = {"digest": f0["digest"], "balance": f0["balance"], "cumulative_issuance": f0["cumulative_issuance"], "signers": signers}
    say(f"  genesis: all {net.n} nodes hold the Foundation's 3,000,000 AGC mint less epoch 0's decay ({f0['balance']}), one signer, one digest")

    # ---- the actors. Cities are chosen from the frozen permutation so the interactions land where the matrix says.
    pc = table[1].cities[0]                                    # pays its demurrage in the block that opens epoch 1, where it is also spilled to
    amounts = load_amounts()
    # the award city: an UNCAPPED Z5 city (4,000 AGC a year, Story 1.24) spilled to in epoch 3
    ca = next(c for c in table[MVP_SPILL_EPOCH].cities if zones[c] == "Z5" and amounts[c] == 4_000 and c != pc)
    other_signer = next(c for c in range(ROSTER_LEN) if c not in (ca, pc))
    res["cities"] = {"payer_city": pc, "payer_spill_epoch": 1, "award_city": ca, "award_zone": zones[ca], "award_spill_epoch": MVP_SPILL_EPOCH}
    say(f"  payer's city {pc} (spilled to in epoch 1, like the block that carries its payment); award city {ca} ({zones[ca]}, spilled to in epoch {MVP_SPILL_EPOCH})")
    stamp = time.strftime("%Y%m%dT%H%M%S")
    wdir = A.RUN / "wallets" / f"story-6-0-{stamp}"
    names = ("a", "b", "m", "w1", "w2", "f1", "f2")
    wal = {n: wdir / f"{n}.agcw" for n in names}
    keys = {n: pay("new", "--wallet", str(p)) for n, p in wal.items()}
    A_cb, M_cb = (keys["a"]["pk"], MVP_TAG), (keys["m"]["pk"], MVP_TAG)
    replay = Replay(EPOCH_LEN, FIRST_RELEASE_DEPTH_LOCALNET)
    fees_at: dict[int, int] = {}          # block height -> the fees the harness KNOWS that block carried (items, Foundation payments)
    mined: dict[int, str] = {}            # height -> hash of the block the harness mined (canonical or not: used for heights only)
    steps: list[dict] = res.setdefault("steps", [])
    MVP_MINE_COINBASE = M_cb

    def tip_now() -> dict:
        return require_single_tip(net, "tip", timeout=a.settle)

    def advance_to(h: int, what: str) -> dict:
        t = tip_now()
        if t["height"] > h:
            raise Fail(f"{what}: the network is at {t['height']}, past the planned height {h}")
        n = h - t["height"]
        if n:
            rows = mine(net, miner, n)
            if len(rows) != n:
                raise Fail(f"{what}: agc_miner printed {len(rows)} of {n} blocks")
            t = require_single_tip(net, what, timeout=a.settle, want=rows[-1]["hash"])
        if t["height"] != h:
            raise Fail(f"{what}: the network is at {t['height']}, expected {h} (something else is mining?)")
        return t

    def mine_one(what: str, expect_height: int) -> dict:
        rows = mine(net, miner, 1)
        if len(rows) != 1 or rows[0].get("degraded", True):
            raise Fail(f"{what}: the block: {rows}")
        if rows[0]["height"] != expect_height:
            raise Fail(f"{what}: mined height {rows[0]['height']}, planned {expect_height}")
        require_single_tip(net, what, timeout=a.settle, want=rows[0]["hash"])
        return rows[0]

    def awards_at(height: int, what: str, **shape) -> dict:
        t = require_awards_agree(awards_on_all(net), height, what)
        if shape:
            require_award_shape(t, what, **shape)
        return t

    def check_model(height: int, cities: list[int], what: str) -> dict:
        """Every node's counters for `cities` equal the model's, to the unit, at `height`."""
        st = replay.state(height)
        for c in cities:
            want = st["counter"].get(c, (0, 0))
            got = city_accounts(net, c)
            bad = {i: v for i, v in got.items() if v != want}
            if bad:
                raise Fail(f"{what}: city {c}'s (demurrage_in, outflow) differ from the model's {want} on nodes {bad}")
        return st

    def foundation_equals_model(height: int, what: str) -> dict:
        st = replay.state(height)
        f = settled_everywhere(net, height)
        want = st["foundation"]
        got = (int(f["balance"]), int(f["cumulative_issuance"]), f["paid"])
        if got != (want["balance"], want["issuance"], want["paid"]):
            raise Fail(f"{what}: the Foundation is (balance, issuance, paid) = {got}, the model says {(want['balance'], want['issuance'], want['paid'])}")
        if f["signers"] != signers:
            raise Fail(f"{what}: the signer set changed")
        return f

    def item_fee(wire: int) -> int:
        return FEE_PRICE * wire

    try:
        # ===================================================================================================================
        # 1. epoch 0: fund the payer (blocks 1-2 pay A's note key), the rest pay the miner wallet M; stop one block before epoch 1
        # ===================================================================================================================
        rows = mine(net, miner, 2, coinbase=A_cb)
        if [r["height"] for r in rows] != [1, 2]:
            raise Fail(f"the funding blocks: {rows}")
        t9 = advance_to(9, "epoch 0")
        say(f"  A funded by blocks 1-2; tip {t9['height']}: the next block opens epoch 1")

        # ===================================================================================================================
        # 2. MECHANISM 2 + 1's counter + 4: a person pays a person in the block that OPENS epoch 1, where the Foundation also spills.
        #    One block carries: the payment, its demurrage settlement (owed -> the payer's city) and the boundary spill (to 300 cities).
        # ===================================================================================================================
        built = pay("build", "--wallet", str(wal["a"]), "--to-wallet", str(wal["b"]), "--amount", str(MVP_PAYMENT_AMOUNT), "--city", str(pc),
                    "--kept-blocks", str(kept_blocks_of(net, miner)), "--tip-height", str(t9["height"]), "--tip-hash", t9["hash"],
                    "--out-dir", str(wdir), "--count", "2")
        if len(built.get("payments", [])) != 2:
            raise Fail("agc_pay build was asked for 2 payments of one note")
        p0, p1 = built["payments"]
        owed = int(p0["owed"])
        if owed <= 0 or p0["epoch"] != 1 or p0["city"] != pc:
            raise Fail(f"the payment should owe on a note one epoch old to city {pc} in epoch 1: {p0}")
        say(f"  a REAL proof ({p0['wire_bytes']} B): owed {owed}, to city {pc}")
        pay_before = counters_on_all(net, pc)
        if len(set(pay_before.values())) != 1:
            raise Fail(f"the nodes disagree about city {pc}'s counter before the payment: {pay_before}")
        # a second city spilled to in epoch 1, and the award city (not spilled to until epoch 3): the payment must move NEITHER by its owed
        cc = table[1].cities[1]
        cc_before, ca_before10 = counters_on_all(net, cc), counters_on_all(net, ca)
        sub = pay("submit", "--payment", p0["file"], "--node", grpc_of(net, miner))
        if sub.get("result") != "accepted":
            raise Fail(f"node {miner} did not accept a real payment: {sub}")
        blk = mine_one("the block with the payment", 10)
        st0 = status_on_all(net, p0["file"])
        require_included_everywhere(st0, 10, "this", net.n)
        each1 = table[1].each
        pay_after = counters_on_all(net, pc)
        require_counters_moved(pay_before, pay_after, owed + each1, f"city {pc}: the payment's demurrage AND epoch 1's spill, one block")
        require_counters_moved(cc_before, counters_on_all(net, cc), each1, f"city {cc} (spilled to in epoch 1, paid by nobody): only the spill")
        require_counters_moved(ca_before10, counters_on_all(net, ca), 0, f"city {ca} (neither paid nor spilled to in epoch 1): nothing")
        # Story 24.7a: no age is published, so the model is told `(city, owed)` alone: its candidate-note check (owed(amount, k(age)) = owed) has no age to run on.
        replay.add(f"at 10 payment {pc} {owed}")
        f10 = foundation_equals_model(10, "the block that carries a payment and a boundary spill")
        steps.append({"step": "payment + demurrage + boundary spill in one block", "height": 10, "city": pc, "owed": owed, "spill_each": each1,
                      "counter_moved_by": owed + each1, "foundation_digest": f10["digest"], "block": blk["hash"]})
        say(f"  block 10: payment spent on all {net.n} nodes; city {pc}'s counter moved by exactly owed {owed} + the spill {each1} = {owed + each1}, no other city by owed; Foundation identical on all, equal to the model")
        dbl = pay("submit", "--payment", p1["file"], "--node", grpc_of(net, second))
        require_refused_verbatim(dbl, LOSER_REASON, f"the note spent once: its double spend offered to node {second}")
        require_counters_moved(pay_before, counters_on_all(net, pc), owed + each1, "after the refused double spend")
        # the recipient's own scan finds the note without the sender's help (D-131), and its wallet shows its TRUE value (D-7) later
        b_scans = {}
        for i in range(net.n):
            copy = wdir / f"b-route-node{i}.agcw"
            shutil.copyfile(wal["b"], copy)
            b_scans[i] = pay("scan", "--wallet", str(copy), "--node", grpc_of(net, i))
        require_found_payment(b_scans, p0["recipient_commitment"], MVP_PAYMENT_AMOUNT, "B's payment")
        steps.append({"step": "the recipient finds the note", "leaf": b_scans[0]["notes"][0]["leaf_index"], "double_spend_reason": dbl["reason"]})
        say(f"  the double spend was refused ({dbl['reason']!r}); B's own scan finds the 100-AGC note on all {net.n} nodes without the sender's help")

        # ===================================================================================================================
        # 3. MECHANISM 3, epoch 2: four awards from city CA (two a block, D-816) (one signed by another city's key: refused), the cap (exact), a sync
        # ===================================================================================================================
        advance_to(19, "epoch 1")
        awards_dir = wdir / "awards"
        awards_dir.mkdir(parents=True, exist_ok=True)
        total_w, sched_w = 10 * COIN + 7, "2500,5000,10000"        # the +7 makes dust visible: the tranches must sum to the total EXACTLY
        total_x, sched_x = 9 * COIN, "5000,10000"
        total_xp, sched_xp = 1 * COIN, "10000"
        reg_epoch = 2
        wire_of_sched = lambda s: AWARD_MIN_WIRE + 2 * len(s.split(","))       # award wire = SignedAward::MIN_WIRE + 2 per checkpoint

        def make_award(label: str, total: int, sched: str, expiry: int, node: int | None, sign_as: int | None = None) -> dict:
            args = ["award", "--city", str(ca), "--total", str(total), "--schedule", sched, "--expiry-epoch", str(expiry), "--out", str(awards_dir / f"{label}.json")]
            if sign_as is not None:
                args += ["--sign-as", str(sign_as)]
            if node is not None:
                args += ["--node", grpc_of(net, node)]
            r = pay(*args)
            if r["wire_bytes"] != wire_of_sched(sched):
                raise Fail(f"award {label}: {r['wire_bytes']} B on the wire, expected {wire_of_sched(sched)}")
            return r

        bad = make_award("badsig", total_xp, sched_xp, reg_epoch, miner, sign_as=other_signer)
        if bad.get("result") != "rejected" or "signature" not in str(bad.get("reason", "")).lower():
            raise Fail(f"an award for city {ca} signed by city {other_signer}'s key must be refused for its signature: {bad}")
        steps.append({"step": "an award signed by ANOTHER city's key", "refused_with": bad["reason"]})
        say(f"  the same award signed by city {other_signer}'s key was refused: {bad['reason']!r}")
        aw = make_award("w", total_w, sched_w, reg_epoch + 5, miner)
        ax = make_award("x", total_x, sched_x, reg_epoch + 5, miner)
        for r, lab in ((aw, "w"), (ax, "x")):
            if r.get("result") != "accepted":
                raise Fail(f"award {lab} (signed by city {ca}'s own key) was refused: {r}")
        # DW-968: the chain takes MAX_AWARDS_PER_CITY_PER_BLOCK = 2 awards of one city a block (D-816), so the third award goes in the NEXT block
        blk = mine_one(f"the block that registers {MVP_AWARDS_PER_CITY_PER_BLOCK} awards", MVP_AWARDS_HEIGHT)
        t = awards_at(MVP_AWARDS_HEIGHT, "after two awards", live=2, releases=0, rows=2)
        for lab, r, total, exp_, sch in (("w", aw, total_w, reg_epoch + 5, sched_w), ("x", ax, total_x, reg_epoch + 5, sched_x)):
            replay.add(f"at {MVP_AWARDS_HEIGHT} award {ca} {total} {exp_} {r['wire_bytes']} {lab} {sch}")
            fees_at[MVP_AWARDS_HEIGHT] = fees_at.get(MVP_AWARDS_HEIGHT, 0) + item_fee(r["wire_bytes"])
        check_model(MVP_AWARDS_HEIGHT, [pc, ca], "after two awards")
        steps.append({"step": "register two awards", "height": MVP_AWARDS_HEIGHT, "table": t, "city": ca})
        say(f"  block {MVP_AWARDS_HEIGHT} (epoch 2): two awards from city {ca} accepted (live 2); every node's counters for city {ca} equal the model")
        # the third award (the one that expires unsynced), alone in the next block; it is registered in epoch 2, so it still expires in epoch 2
        axp = make_award("expiring", total_xp, sched_xp, reg_epoch, miner)
        if axp.get("result") != "accepted":
            raise Fail(f"award expiring (signed by city {ca}'s own key) was refused: {axp}")
        blk = mine_one("the block that registers the third award", MVP_THIRD_AWARD_HEIGHT)
        t = awards_at(MVP_THIRD_AWARD_HEIGHT, "after three awards", live=3, releases=0, rows=3)
        replay.add(f"at {MVP_THIRD_AWARD_HEIGHT} award {ca} {total_xp} {reg_epoch} {axp['wire_bytes']} expiring {sched_xp}")
        fees_at[MVP_THIRD_AWARD_HEIGHT] = fees_at.get(MVP_THIRD_AWARD_HEIGHT, 0) + item_fee(axp["wire_bytes"])
        check_model(MVP_THIRD_AWARD_HEIGHT, [pc, ca], "after three awards")
        steps.append({"step": "register the third award", "height": MVP_THIRD_AWARD_HEIGHT, "table": t, "city": ca})
        say(f"  block {MVP_THIRD_AWARD_HEIGHT} (epoch 2): the third award accepted (live 3); every node's counters for city {ca} equal the model")

        # the cap, to the unit: the model says the largest award city CA can still claim this epoch; one unit more is refused by the CAP
        wire_edge = wire_of_sched("10000")
        tmax = replay.probe(ca, MVP_EDGE_HEIGHT, wire_edge)
        if tmax < 2 * COIN:
            raise Fail(f"the model's cap probe found only {tmax} claimable: the scenario's numbers have drifted")
        over = make_award("over", tmax + 1, "10000", reg_epoch + 1, miner)
        if over.get("result") != "rejected" or "cap" not in str(over.get("reason", "")).lower():
            raise Fail(f"an award one unit above the cap ({tmax + 1}) must be refused by the monthly cap: {over}")
        replay.refuse(MVP_EDGE_HEIGHT, f"award {ca} {tmax + 1} {reg_epoch + 1} {wire_edge} over 10000")
        edge = make_award("edge", tmax, "10000", reg_epoch + 1, miner)
        if edge.get("result") != "accepted":
            raise Fail(f"the largest award the model accepts ({tmax}) was refused by the node: {edge}")
        steps.append({"step": "a claim above the cap", "largest_accepted": tmax, "refused_at": tmax + 1, "reason": over["reason"]})
        say(f"  the cap, to the unit: {tmax} accepted, {tmax + 1} refused ('{over['reason']}'); the model and all {net.n} nodes agree")
        replay.add(f"at {MVP_EDGE_HEIGHT} award {ca} {tmax} {reg_epoch + 1} {wire_edge} edge 10000")
        fees_at[MVP_EDGE_HEIGHT] = fees_at.get(MVP_EDGE_HEIGHT, 0) + item_fee(wire_edge)
        # the worker claims from their own wallet: the first sync binds the payee (the WIPF encumbers at registration, under the cap above)
        sw = pay("sync", "--award", str(awards_dir / "w.json"), "--payee-pk", keys["w1"]["pk"], "--node", grpc_of(net, miner))
        sx = pay("sync", "--award", str(awards_dir / "x.json"), "--payee-pk", keys["w2"]["pk"], "--node", grpc_of(net, miner))
        item_accepted(sw, "sync of award w")
        item_accepted(sx, "sync of award x")
        replay.add(f"at {MVP_EDGE_HEIGHT} sync w {sw['wire_bytes']}")
        replay.add(f"at {MVP_EDGE_HEIGHT} sync x {sx['wire_bytes']}")
        fees_at[MVP_EDGE_HEIGHT] += item_fee(sw["wire_bytes"]) + item_fee(sx["wire_bytes"])
        blk = mine_one("the block with the edge award and two syncs", MVP_EDGE_HEIGHT)
        t = awards_at(MVP_EDGE_HEIGHT, "after the syncs", live=4, releases=0, rows=4)
        check_model(MVP_EDGE_HEIGHT, [ca], "after the cap probe and the syncs")
        steps.append({"step": "the workers claim: payees bound by the first sync", "height": MVP_EDGE_HEIGHT, "table": t})
        say(f"  block {MVP_EDGE_HEIGHT}: the edge award registered, both workers' first syncs bound their payees (live 4)")

        # ===================================================================================================================
        # 4. EXPIRY (D-129) and the INTERACTION "a Foundation spill and a city payout in one epoch": epoch 3 spills to city CA
        # ===================================================================================================================
        advance_to(29, "epoch 2")
        before = awards_at(29, "before epoch 3", live=4)
        ca_b = require_city_account_agrees(city_accounts(net, ca), "city CA before epoch 3")
        blk = mine_one("epoch 3's opening block", 30)
        after = awards_at(30, "after epoch 3's boundary", live=3)
        if (after["tombstones"], after["settled"]) != (before["tombstones"], before["settled"]):
            raise Fail(f"the expired award should leave the table whole, not linger: {before} -> {after}")
        ca_after = require_city_account_agrees(city_accounts(net, ca), "city CA after epoch 3")
        spill3 = table[3].each
        if ca_after[0] - ca_b[0] != spill3 or ca_after[1] != ca_b[1]:
            raise Fail(f"city {ca} should gain exactly the spill {spill3} in block 30 and pay nothing: {ca_b} -> {ca_after}")
        check_model(30, [ca, pc], "epoch 3's boundary")
        foundation_equals_model(30, "epoch 3's boundary")
        steps.append({"step": "expiry by a CREDIT: the spill prunes the expired award", "height": 30, "live_before": before["live"], "live_after": after["live"], "spill_each": spill3})
        say(f"  block 30 (epoch 3): the Foundation spill credited city {ca} {spill3}; the unsynced award that expired in epoch 2 left the live set (4 -> 3) in the SAME block, with no item of the city's in it")
        # a sync against the expired award is refused: its row was pruned
        sx_exp = pay("sync", "--award", str(awards_dir / "expiring.json"), "--payee-pk", keys["w1"]["pk"], "--node", grpc_of(net, miner))
        if sx_exp.get("result") != "rejected":
            raise Fail(f"a sync against an expired, pruned award must be refused: {sx_exp}")
        replay.refuse(31, f"sync expiring {sx_exp['wire_bytes']}")
        # release 1 in the SAME EPOCH as the spill (a city payout and a Foundation spill in one epoch)
        r1 = pay("release", "--award", str(awards_dir / "w.json"), "--n", "1", "--node", grpc_of(net, miner))
        item_accepted(r1, "release 1 of award w")
        blk = mine_one("release 1", 31)
        replay.add(f"at 31 release w 2500 {r1['wire_bytes']}")
        fees_at[31] = item_fee(r1["wire_bytes"])
        t = awards_at(31, "after release 1", releases=1)
        st = check_model(31, [ca], "release 1")
        tranche1 = total_w * 2500 // 10000
        if st["counter"][ca][1] != (tranche1 + item_fee(aw["wire_bytes"]) + item_fee(ax["wire_bytes"]) + item_fee(axp["wire_bytes"]) + item_fee(wire_edge)
                                    + item_fee(sw["wire_bytes"]) + item_fee(sx["wire_bytes"]) + item_fee(r1["wire_bytes"])):
            raise Fail("the model's outflow for city CA is not the first tranche plus the items' fees: the harness and the model disagree about what was paid")
        steps.append({"step": "release 1, in the epoch the city was spilled to", "height": 31, "epoch": 3, "tranche": tranche1, "table": t,
                      "expired_sync_refused_with": sx_exp["reason"]})
        say(f"  block 31 (epoch 3, the epoch city {ca} was spilled to): release 1 paid {tranche1} ({AWARD_TRANCHES[0] / COIN:g} AGC + 1 unit of the 7 the dust test added); a sync against the expired award was refused: {sx_exp['reason']!r}")
        # a replayed link pays nothing
        rr = pay("release", "--award", str(awards_dir / "w.json"), "--n", "1", "--node", grpc_of(net, miner))
        if rr.get("result") != "rejected":
            raise Fail(f"a replayed link must pay nothing and be refused: {rr}")
        replay.refuse(32, f"release w 2500 {rr['wire_bytes']}")
        steps.append({"step": "a replayed link", "refused_with": rr["reason"]})
        say(f"  the same link offered again was refused: {rr['reason']!r}; nothing moved")

        # ===================================================================================================================
        # 5. epoch 4: release 2 and award x's first tranche; the edge award (expired) is pruned by the city's own item (D-132);
        #    then x is CANCELLED mid-flight: only the remainder returns, the paid tranche stays paid
        # ===================================================================================================================
        advance_to(40, "epoch 3")
        awards_at(40, "before epoch 4's items", live=3)
        r2 = pay("release", "--award", str(awards_dir / "w.json"), "--n", "2", "--node", grpc_of(net, miner))
        rx1 = pay("release", "--award", str(awards_dir / "x.json"), "--n", "1", "--node", grpc_of(net, miner))
        item_accepted(r2, "release 2 of award w")
        item_accepted(rx1, "release 1 of award x")
        blk = mine_one("releases in epoch 4", 41)
        replay.add(f"at 41 release w 5000 {r2['wire_bytes']}")
        replay.add(f"at 41 release x 5000 {rx1['wire_bytes']}")
        fees_at[41] = item_fee(r2["wire_bytes"]) + item_fee(rx1["wire_bytes"])
        t = awards_at(41, "after epoch 4's releases", live=2, releases=3)
        check_model(41, [ca], "epoch 4's releases")
        steps.append({"step": "release 2 and award x's first tranche; the edge award pruned by the city's own items", "height": 41, "table": t})
        say("  block 41: release 2 of w and release 1 of x paid; the expired edge award left the live set (3 -> 2): a city that acts regains its cap (D-132)")
        cx = pay("cancel", "--award", str(awards_dir / "x.json"), "--node", grpc_of(net, miner))
        item_accepted(cx, "cancel of award x")
        ca_pre = require_city_account_agrees(city_accounts(net, ca), "city CA before the cancellation")
        blk = mine_one("the cancellation", 42)
        replay.add(f"at 42 cancel x {cx['wire_bytes']}")
        fees_at[42] = item_fee(cx["wire_bytes"])
        t = awards_at(42, "after the cancellation", live=1)
        ca_post = require_city_account_agrees(city_accounts(net, ca), "city CA after the cancellation")
        if ca_post[0] != ca_pre[0] or ca_post[1] - ca_pre[1] != item_fee(cx["wire_bytes"]):
            raise Fail(f"a cancellation pays nobody: city {ca}'s outflow should move by the item's fee only: {ca_pre} -> {ca_post}")
        st = check_model(42, [ca], "the cancellation")
        enc, dis, _ = st["treasury"][ca]
        paid_x = total_x * 5000 // 10000
        rem_x = total_x - paid_x
        # the encumbrance, in the model's own terms: every award's WHOLE total went in at registration; what has come back is what was PAID
        # (w's two tranches, x's one) plus x's cancelled remainder, plus the two expired awards' unpaid totals (pruned): nothing is kept, nothing is created
        want_enc = total_w + total_x + total_xp + tmax
        want_dis = total_w * 5000 // 10000 + paid_x + rem_x + total_xp + tmax
        if (enc, dis) != (want_enc, want_dis):
            raise Fail(f"the model's encumbrance after the cancellation is ({enc}, {dis}); the harness's own arithmetic says ({want_enc}, {want_dis})")
        if st["award"]["x"]["released"] != paid_x or not st["award"]["x"]["settled"] or st["award"]["x"]["progress_bps"] != 5000:
            raise Fail(f"the model says award x is {st['award']['x']} after its cancellation: the paid tranche must stand and the award be settled")
        steps.append({"step": "cancel award x mid-flight", "height": 42, "paid_tranche": paid_x, "remainder_returned": rem_x, "outflow_moved_by_fee_only": ca_post[1] - ca_pre[1], "table": t,
                      "model_encumbered_total": enc, "model_disencumbered_total": dis})
        say(f"  block 42: award x cancelled after its first tranche ({paid_x} paid, stays paid): city {ca}'s outflow moved by the item's fee only; the model returns exactly the remainder {rem_x}")
        rx = pay("release", "--award", str(awards_dir / "x.json"), "--n", "2", "--node", grpc_of(net, miner))
        if rx.get("result") != "rejected":
            raise Fail(f"a cancelled award must pay nothing more: {rx}")
        replay.refuse(43, f"release x 10000 {rx['wire_bytes']}")
        say(f"  a release against the cancelled award was refused: {rx['reason']!r}")

        # ===================================================================================================================
        # 6. epoch 5: the last link; the tranches sum to the award's total EXACTLY. Then the FOUNDATION pays a person, through a node that does not mine.
        # ===================================================================================================================
        advance_to(50, "epoch 4")
        r3 = pay("release", "--award", str(awards_dir / "w.json"), "--n", "3", "--node", grpc_of(net, miner))
        item_accepted(r3, "release 3 of award w")
        blk = mine_one("the last link", 51)
        replay.add(f"at 51 release w 10000 {r3['wire_bytes']}")
        fees_at[51] = item_fee(r3["wire_bytes"])
        t = awards_at(51, "after the last link", releases=4)
        st = check_model(51, [ca], "the last link")
        aw_state = st["award"]["w"]
        if (aw_state["released"], aw_state["total"], aw_state["settled"]) != (total_w, total_w, True):
            raise Fail(f"the model says award w released {aw_state['released']} of {aw_state['total']}")
        # the payee's wallet holds exactly the three tranches, summing to the total, from the nodes' own routes
        w1_scans = {}
        for i in range(net.n):
            copy = wdir / f"w1-route-node{i}.agcw"
            shutil.copyfile(wal["w1"], copy)
            w1_scans[i] = pay("scan", "--wallet", str(copy), "--node", grpc_of(net, i))
        w2_scan = pay("scan", "--wallet", str(wal["w2"]), "--node", grpc_of(net, miner))
        due1 = total_w * 2500 // 10000
        due2 = total_w * 5000 // 10000 - due1
        due3 = total_w - due1 - due2
        for i, s in w1_scans.items():
            amounts = sorted(int(n["amount"]) for n in s["notes"])
            if amounts != sorted([due1, due2, due3]) or sum(amounts) != total_w:
                raise Fail(f"node {i}'s route shows the payee the notes {amounts}; the three tranches are {[due1, due2, due3]}, summing to {total_w}")
        if sorted(int(n["amount"]) for n in w2_scan["notes"]) != [paid_x]:
            raise Fail(f"award x's payee should hold exactly its one tranche {paid_x}: {w2_scan['notes']}")
        steps.append({"step": "three tranches pay exactly the total", "tranches": [due1, due2, due3], "sum": due1 + due2 + due3, "total": total_w, "height": 51,
                      "x_payee_holds": paid_x})
        say(f"  block 51: the last link; the payee's own scan on all {net.n} nodes finds {due1} + {due2} + {due3} = {total_w} exactly (no dust); award x's payee holds only the {paid_x} paid before the cancellation")

        # ---- the Foundation pays a person: submitted to a node that does NOT mine, relayed, mined elsewhere (DW-531)
        fnd = settled_everywhere(net, 51)
        require_foundation_model(fnd, table[5], signers, "before the first Foundation payment (the harness's own Python model)")
        foundation_equals_model(51, "before the first Foundation payment (reference/phase1-math)")
        seq1 = fnd["paid"]
        if seq1 != 0:
            raise Fail(f"the Foundation should have paid nobody yet: paid = {seq1}")
        amt1, purpose1 = MVP_FOUNDATION_PAYMENTS[0]
        fp1 = foundation_pay_item(net, seq1, amt1, keys["f1"]["pk"], purpose1, submitter)
        item_accepted(fp1, "the Foundation's first payment")
        time.sleep(a.item_wait)            # the relay (method 7 of t/agcsync/1, kind 5) carries it to every node, the miner's lane included
        blk = mine_one("the Foundation's payment", 52)
        f52 = settled_everywhere(net, 52)
        replay.add(f"at 52 fpay {amt1} {fp1['fee']}")
        fees_at[52] = fp1["fee"]
        if f52["paid"] != 1:
            raise Fail(f"the block mined at node {miner} does not carry the Foundation payment offered to node {submitter} (paid = {f52['paid']}): the relay did not reach the miner's lane within {a.item_wait:.0f}s")
        foundation_equals_model(52, "after the Foundation's first payment")
        f1_scans = {}
        for i in range(net.n):
            copy = wdir / f"f1-route-node{i}.agcw"
            shutil.copyfile(wal["f1"], copy)
            f1_scans[i] = pay("scan", "--wallet", str(copy), "--node", grpc_of(net, i))
        for i, s in f1_scans.items():
            if [int(n["amount"]) for n in s["notes"]] != [amt1] or s["public_notes_seen"] < 1:
                raise Fail(f"node {i}'s route shows the Foundation's recipient {s['notes']}, expected one note of {amt1}")
        refusals = {}
        for what, kw in (("a replay of the same sequence number", dict(seq=seq1, amount=amt1, pk=keys["f2"]["pk"], purpose=purpose1)),
                         ("a payment below 1 AGC", dict(seq=seq1 + 1, amount=COIN - 1, pk=keys["f2"]["pk"], purpose=purpose1)),
                         ("a payment with no stated purpose", dict(seq=seq1 + 1, amount=amt1, pk=keys["f2"]["pk"], purpose="  . "))):
            r = foundation_pay_item(net, kw["seq"], kw["amount"], kw["pk"], kw["purpose"], miner)
            if r.get("result") != "rejected":
                raise Fail(f"{what} must be refused: {r}")
            refusals[what] = r["reason"]
        steps.append({"step": "the Foundation pays a person (DW-531)", "height": 52, "seq": seq1, "amount": amt1, "fee": fp1["fee"], "purpose": purpose1,
                      "submitted_to": submitter, "mined_at": miner, "paid_on_all_nodes": f52["paid"], "digest": f52["digest"], "refusals": refusals})
        say(f"  block 52: the Foundation paid {amt1 // COIN:,} AGC for {purpose1!r}, submitted to node {submitter} ({'which mines nothing' if submitter != miner else 'the one node, which also mines: no relay'}) and mined at node {miner}: "
            f"paid = 1 and one digest on all {net.n}; the recipient's own scan finds the note; refused: {'; '.join(sorted(refusals))}")

        # ===================================================================================================================
        # 7. A REORG ACROSS AN EPOCH BOUNDARY: the second Foundation payment goes to the winning half only; all ten end byte-identical
        # ===================================================================================================================
        advance_to(57, "epoch 5")
        amt2, purpose2 = MVP_FOUNDATION_PAYMENTS[1]
        pdata: dict = {}
        if not quick:
            half_b = net.half("b")
            mb = half_b[0]
            offered: dict = {}

            def offer2() -> None:
                r = foundation_pay_item(net, 1, amt2, keys["f2"]["pk"], purpose2, mb)
                item_accepted(r, "the Foundation's second payment, offered to half B's miner with the partition standing")
                offered.update(r)

            def look(net_, ha, hb, sa, sb, r):
                fa = require_foundation_agreement(net_, sa["height"], ha)
                fb = require_foundation_agreement(net_, sb["height"], hb)
                if (fa["paid"], fb["paid"]) != (1, 2) or fa["digest"] == fb["digest"]:
                    raise Fail(f"before the heal half A should have paid 1 and half B 2, with different digests: A {fa['paid']}/{fa['digest'][:8]} B {fb['paid']}/{fb['digest'][:8]}")
                r["foundation_before_heal"] = {"a": {"height": sa["height"], "paid": fa["paid"], "digest": fa["digest"]},
                                               "b": {"height": sb["height"], "paid": fb["paid"], "digest": fb["digest"]}}
                say(f"  before the heal: half A (height {sa['height']}, paid 1) and half B ({sb['height']}, paid 2) each crossed epoch 6's boundary on their own chain")

            b = argparse.Namespace(**{**vars(a), "blocks_a": a.part_a, "blocks_b": a.part_b, "on_diverged": look, "on_partitioned": offer2})
            say(f"mvp reorg: fork at 57, boundary 60 inside BOTH sides: A mines {a.part_a}, B mines {a.part_b}; the Foundation's second payment is offered to node {mb} (half B) with the partition standing")
            cmd_partition_heal(b, net, pdata)
            res["reorg_across_a_boundary"] = pdata | {"second_payment": offered}
            replay.add(f"at 58 fpay {amt2} {offered['fee']}")
            fees_at[58] = offered["fee"]
            tip_end = 57 + a.part_b + 3
        else:
            r = foundation_pay_item(net, 1, amt2, keys["f2"]["pk"], purpose2, submitter)
            item_accepted(r, "the Foundation's second payment")
            time.sleep(a.item_wait)
            mine_one("the second Foundation payment", 58)
            replay.add(f"at 58 fpay {amt2} {r['fee']}")
            fees_at[58] = r["fee"]
            tip_end = 57 + a.part_b + 3
            advance_to(tip_end, "quick: the same height the reorg leg reaches")
        t = tip_now()
        if t["height"] != tip_end:
            raise Fail(f"after the reorg leg the network is at {t['height']}, expected {tip_end}")
        agree = agreement_at_every_height(net)
        foundation_equals_model(tip_end, "after the reorg across a boundary" if not quick else "after the second payment")
        check_model(tip_end, [pc, ca], "after the reorg across a boundary")
        steps.append({"step": "reorg across an epoch boundary" if not quick else "second Foundation payment", "tip": t["height"], "agreement": agree})
        say(f"  {'healed' if not quick else 'done'}: one tip at {t['height']}, all {net.n} nodes byte-identical at every height 0..{agree['tip_height']} ({agree['headers_compared']} hashes), the Foundation (paid 2) equal to the model")

        # ===================================================================================================================
        # 8. The YEAR BOUNDARY (epoch 12): the mint of 3,000,000 AGC in one block, on all ten nodes
        # ===================================================================================================================
        if not quick:
            yh = EPOCH_LEN * MVP_YEAR_EPOCH
            advance_to(yh - 1, "to the year boundary")
            fb = foundation_equals_model(yh - 1, "before the year boundary")
            blk = mine_one("the year boundary", yh)
            fa_ = foundation_equals_model(yh, "the year boundary")
            jump = int(fa_["cumulative_issuance"]) - int(fb["cumulative_issuance"])
            if jump != FOUNDATION_MINT:
                raise Fail(f"the year boundary minted {jump}, expected {FOUNDATION_MINT}")
            steps.append({"step": "the year boundary mints 3,000,000 AGC", "height": yh, "epoch": MVP_YEAR_EPOCH, "issuance_jump": jump, "digest": fa_["digest"]})
            say(f"  block {yh} (epoch {MVP_YEAR_EPOCH}, the year boundary): +{jump // COIN:,} AGC of cumulative issuance in one block on all {net.n} nodes, one digest, equal to the model")
            tip_end = yh + 3
            advance_to(tip_end, "past the year boundary")
        else:
            advance_to(tip_end + 4, "quick: a few more blocks")
            tip_end += 4

        # ===================================================================================================================
        # 9. THE FINAL STATE against the model: every city counter, to the unit, on every node; the Foundation; the award table
        # ===================================================================================================================
        t = tip_now()
        T = t["height"]
        agree = agreement_at_every_height(net)
        require_healthy(net)
        res["legacy_tips_after"] = require_legacy_unmoved(net)
        model = replay.state(T)
        res["model"] = {k: v for k, v in model.items() if k not in ("counter", "treasury", "award")} | {"cities_with_counters": len(model["counter"])}
        nodes_read = list(dict.fromkeys([0, net.n - 1])) if quick else list(range(net.n))
        t0 = time.monotonic()
        everything = all_city_counters(net, nodes_read)
        want_counters = model["counter"]
        for i, got in everything.items():
            if got != want_counters:
                diff = [(c, got.get(c), want_counters.get(c)) for c in sorted(set(got) | set(want_counters)) if got.get(c) != want_counters.get(c)]
                raise Fail(f"node {i}'s city counters differ from the model's in {len(diff)} cities, e.g. (city, node, model) {diff[:4]}")
        res["final_counters"] = {"nodes": nodes_read, "cities_read_per_node": ROSTER_LEN, "cities_with_nonzero_counters": len(want_counters), "seconds": round(time.monotonic() - t0, 1),
                                 "sum_demurrage_in": sum(v[0] for v in want_counters.values()), "sum_outflow": sum(v[1] for v in want_counters.values())}
        say(f"  FINAL: all {ROSTER_LEN} city counters on {len(nodes_read)} node(s) ({len(want_counters)} non-zero) equal the model's to the unit")
        f = foundation_equals_model(T, "the final Foundation")
        awt = awards_at(T, "the final award table")
        if awt["releases_made"] != 4:
            raise Fail(f"four releases were made (w1, w2, w3, x1); the table says {awt['releases_made']}")
        res["final_award_table"] = awt
        top = T // EPOCH_LEN
        seen_groups: list[set[int]] = []
        for e in range(top + 1):
            s_ = table[e]
            group = set(s_.cities)
            if len(s_.cities) != SPILL_CITIES or len(group) != SPILL_CITIES:
                raise Fail(f"epoch {e}'s spill selects {len(group)} distinct cities of {len(s_.cities)}, not exactly {SPILL_CITIES}")
            if seen_groups and group & seen_groups[-1]:
                raise Fail(f"epochs {e - 1} and {e} spill to some of the SAME cities: {sorted(group & seen_groups[-1])[:3]}")
            if s_.owed - s_.each * SPILL_CITIES not in range(SPILL_CITIES):
                raise Fail(f"epoch {e}: the remainder of the equal split must be 0..{SPILL_CITIES - 1} base units")
            seen_groups.append(group)
        res["spills"] = {"epochs": top + 1, "cities_per_epoch": SPILL_CITIES, "consecutive_groups_disjoint": True,
                         "year_boundaries": [e for e in range(top + 1) if e % EPOCHS_PER_YEAR == 0]}
        # the three issuance streams: block rewards (the emission curve, no Foundation term), Mechanism 1's mint at payout, the Foundation's mint
        rewards = A.emission_schedule(T)
        reward_total = sum(rewards)
        foundation_issued = int(f["cumulative_issuance"])
        city_minted = model["city_minted_total"]
        # identity 1 (Mechanisms 2 + 4, all from node reads and the harness's record): every unit of demurrage_in is a payment's owed or a Foundation spill, and the
        # Foundation's issuance is exactly what it holds, what it spilled, and what it paid out (plus fees)
        spilled_by_node = foundation_issued - int(f["balance"]) - model["paid_out"]
        sum_din = sum(v[0] for v in everything[nodes_read[0]].values())
        if sum_din != model["owed_total"] + spilled_by_node:
            raise Fail(f"the Foundation's issuance {foundation_issued} = balance {f['balance']} + spilled + paid out {model['paid_out']}; the nodes' counters hold demurrage_in "
                       f"{sum_din}, which is not the payments' owed {model['owed_total']} + the spill {spilled_by_node}")
        if spilled_by_node != model["spilled"]:
            raise Fail(f"the model spilled {model['spilled']}; the nodes' Foundation numbers imply {spilled_by_node}")
        # identity 2 (R-23 and the block rewards): every matured coinbase is the emission curve's reward plus the fees the block carried
        scans = {}
        for n_ in ("m", "a"):
            copy = wdir / f"{n_}-final.agcw"
            shutil.copyfile(wal[n_], copy)
            scans[n_] = pay("scan", "--wallet", str(copy), "--node", grpc_of(net, miner))
        m_notes = sorted(scans["m"]["notes"], key=lambda n: n["leaf_index"])
        a_cb = sorted((n for n in scans["a"]["notes"] if n["stamp"] == 0), key=lambda n: n["leaf_index"])
        if len(a_cb) != 2 or len(m_notes) != T - 2 - 2:
            raise Fail(f"R-23: expected A's 2 coinbases and M's {T - 4} (blocks 3..{T - 2}); found {len(a_cb)} and {len(m_notes)}")
        per_block = {h: int(n["amount"]) for h, n in zip([1, 2], a_cb)} | {h: int(n["amount"]) for h, n in zip(range(3, T - 1), m_notes)}
        residual = {}
        for h, amount in per_block.items():
            extra = amount - rewards[h - 1] - fees_at.get(h, 0)
            if extra != 0:
                residual[h] = extra
        if list(residual) != [10] or residual[10] != FEE_PRICE * int(p0["wire_bytes"]):
            raise Fail(f"R-23: every matured coinbase must equal the emission reward plus the fees the harness knows; the unexplained residue is {residual} "
                       f"(only block 10 may have one, and it must be exactly the payment's fee: {FEE_PRICE} x {p0['wire_bytes']} B)")
        generated_check = sum(per_block.values()) - sum(fees_at.get(h, 0) for h in per_block) - residual[10]
        if generated_check != sum(rewards[h - 1] for h in per_block):
            raise Fail("R-23: the rewards minted do not sum to the emission curve's")
        res["r23"] = {"blocks_checked": len(per_block), "payment_fee_in_block_10": residual[10],
                      "boundary_blocks_checked": [h for h in per_block if h % EPOCH_LEN == 0], "foundation_mints_in_chain": foundation_issued // FOUNDATION_MINT}
        res["supply"] = {"block_rewards_1_to_T": reward_total, "mechanism_1_mint_at_payout": city_minted, "foundation_issuance": foundation_issued,
                         "created_in_total": reward_total + city_minted + foundation_issued, "height": T}
        say(f"  R-23 (D-69): the rewards of blocks 1..{T - 2} equal the emission curve to the unit on a chain that carried {foundation_issued // FOUNDATION_MINT} Foundation mint(s), "
            f"{T // EPOCH_LEN + 1} epoch boundaries with their spills and 2 Foundation payments; the only residue is block 10's payment fee ({residual[10]} = {FEE_PRICE} x {p0['wire_bytes']} B)")
        say(f"  three issuance streams: block rewards {reward_total / COIN:,.3f} + Mechanism 1's mint {city_minted / COIN:,.9f} + the Foundation's {foundation_issued // COIN:,} AGC")
        # the wallet shows TRUE value (D-7): B's 100 AGC, received in epoch 1, is worth less now, by the consensus rule
        bv = pay("value", "--wallet", str(wdir / "b-route-node0.agcw"), "--height", str(T))
        note = bv["notes"][0]
        want_true, want_owed = true_value_of(int(note["face"]), int(note["age"]))
        epoch_now = T // EPOCH_LEN
        if note["age"] != epoch_now - note["stamp"] or int(note["true_value"]) != want_true or int(note["owed"]) != want_owed or not want_true < int(note["face"]):
            raise Fail(f"D-7: the wallet shows {note}; the consensus rule gives true value {want_true}, owed {want_owed} at age {epoch_now - note['stamp']}")
        res["true_value"] = {"face": note["face"], "age": note["age"], "true_value": note["true_value"], "owed": note["owed"]}
        say(f"  D-7: B's note (face {int(note['face']) // COIN} AGC, age {note['age']}) is shown at its true value {int(note['true_value']) / COIN:,.9f} AGC, as the consensus rule computes it")
    finally:
        MVP_MINE_COINBASE = None
    res["events"] = replay.lines
    res["agreement"] = agree
    res["not_shown"] = {
        "proof_of_work": "localnet difficulty is 1: the miner does no hashing",
        "propagation": "loopback: agreement is shown, how a block travels a real network is not",
        "scale": "ten nodes, one machine, a handful of payments",
        "audit": "nothing here is audited (I-9); the circuit and the award format are [CANDIDATE]",
        "mechanism_1_mint": "no node read exposes `minted`; the model derives it from the nodes' own counters",
    }
    say(f"  all {net.n} nodes agree at every height 0..{res['agreement']['tip_height']}; every engine healthy; negative control: {legacy_verdict(res['legacy_tips_after'])}")


# --------------------------------------------------------------------------------------------------------------
# young-city-cap (Story 11.2, D-209): the PLAIN 10 % cap on ten real nodes, in a city's first epochs, where the floor used to bind.
# The expected values come from the model: `mvp_replay`'s `probe` (the crate's own `Treasury::cap_for`/`claim`/`charge_fee`, the one copy
# of the rule: this harness keeps NO copy of the cap formula). Agreement and arithmetic only: loopback, difficulty 1, no propagation, no audit.
# --------------------------------------------------------------------------------------------------------------
MIN_AWARD_TOTAL = COIN           # mechanisms.md section 2 (D-130)
YC_RAMP_LAST = 6                 # epochs 1..6: the ramp (no award has expired yet: the first expiry, epoch 1 + 5, is pruned in epoch 7)
YC_LONG_LAST = 14                # epochs 7..14: the city claims the model's maximum EVERY epoch (scenario d)
YC_PARTITION_EPOCH = 15          # the partition forks at height 157 and crosses the boundary at 160 (scenario e)
YC_AWARD_WIRE = AWARD_MIN_WIRE + 2   # `SignedAward::MIN_WIRE` + 2 per checkpoint, one checkpoint (as the mvp leg's `wire_of_sched`)
YC_FIRST_EPOCH_CAP = 33_333_333_333   # a TRIPWIRE, not the rule: the figure mechanisms.md section 2 states for a Z5 city's first epoch (33.33 AGC)
YC_MONTH_ENTITLEMENT = 4_000 * COIN // 12   # a Z5 city's deposit for one epoch (mechanisms.md section 2): the ceiling the ramp climbs toward


def pick_young_city(perm: list[int], zones: list[str], last_epoch: int, amounts: list[int] | None = None) -> int:
    """The first Z5 city the Foundation's spill never reaches in epochs 0..`last_epoch` (its counter then moves by nothing but its own items).
    With `amounts` (`load_amounts`), only an UNCAPPED Z5 city, at exactly 4,000 AGC a year (Story 1.24: the tripwires below are that rate's)."""
    spilled = {perm[p] for e in range(last_epoch + 1) for p in positions_for_epoch(e)}
    for c, z in enumerate(zones):
        if z == "Z5" and c not in spilled and (amounts is None or amounts[c] == 4_000):
            return c
    raise Fail(f"no Z5 city is left out of the spill walk through epoch {last_epoch}")


def check_ramp(maxima: dict[int, int]) -> None:
    """The model's largest acceptable award, epoch by epoch: positive, and (epochs 1..YC_RAMP_LAST) strictly growing and below one
    epoch's entitlement. A zero is a city emptied; a drop in the ramp is a cap that did not follow `available`."""
    for e, m in sorted(maxima.items()):
        if m < MIN_AWARD_TOTAL:
            raise Fail(f"epoch {e}: the model's largest acceptable award is {m}, below the 1 AGC minimum: the city was emptied")
        if e <= YC_RAMP_LAST and m >= YC_MONTH_ENTITLEMENT:
            # (only while the city holds fewer than ten epochs of income: later, with expired awards back in `available`, 10 % of it may pass one epoch's deposit)
            raise Fail(f"epoch {e}: the largest acceptable award {m} reaches a whole epoch's entitlement {YC_MONTH_ENTITLEMENT}: the cap is not 10 %")
    missing = [e for e in range(1, YC_RAMP_LAST + 1) if e not in maxima]
    if missing:
        raise Fail(f"the ramp is incomplete: no largest-award reading for epochs {missing}")
    ramp = [maxima[e] for e in sorted(maxima) if e <= YC_RAMP_LAST]
    if any(b <= a for a, b in zip(ramp, ramp[1:])):
        raise Fail(f"the ramp does not grow epoch by epoch toward the city's income: {ramp}")


CAP_REFUSAL = "exceeds the epoch's commitment cap"     # the model's own words for both refusals (`Treasury::claim`, `charge_fee`), which the node passes through


def require_cap_refusal(r: dict, what: str) -> None:
    """The node refused the item, and for THE CAP: its reason holds the cap rule's own phrase, not just the letters "cap"."""
    if r.get("result") != "rejected" or CAP_REFUSAL not in str(r.get("reason", "")):
        raise Fail(f"{what}: must be refused by the commitment cap ({CAP_REFUSAL!r}): {r}")


def require_claimable(tmax: int, what: str) -> None:
    if tmax < MIN_AWARD_TOTAL:
        raise Fail(f"{what}: the model's largest acceptable award is {tmax}, below the 1 AGC minimum: nothing can be offered")


def expected_award_table(st: dict) -> tuple[int, int]:
    """What the model says the award table must show, as (live, rows): `live` = awards registered and neither settled nor pruned;
    `rows` = every award registered (not yet pruned, plus pruned), since lazy expiry moves a row to a tombstone and never loses one."""
    live = sum(1 for r in st["award"].values() if not r["settled"])
    return live, len(st["award"]) + len(st.get("pruned", []))


@ends_on_liveness("young-city-cap")
def cmd_young_city_cap(a: argparse.Namespace, net: A.Net, res: dict) -> None:
    if net.n < 4:
        raise Fail("young-city-cap needs at least four nodes (a partition into two halves)")
    miner = a.miner
    if not 0 <= miner < net.n:
        raise Fail(f"--miner {miner} is not a node of this {net.n}-node network")
    half_a, half_b = net.half("a"), net.half("b")
    ma, mb = half_a[0], half_b[0]
    say(f"young-city-cap: the plain 10 % cap (D-209) on {net.n} nodes, epoch {EPOCH_LEN} blocks by configuration, a Z5 city from epoch 1; "
        f"expected values from reference/phase1-math's own arithmetic (mvp_replay). AGREEMENT and ARITHMETIC only: loopback, no proof of work, no propagation, no audit")
    require_epoch_constants()
    res["epoch_constant_unchanged"] = {"mainnet": 43_200, "testnet": 1_440, "localnet": EPOCH_LEN}
    perm, zones = load_permutation(), load_zones()
    city = pick_young_city(perm, zones, YC_PARTITION_EPOCH + 2, load_amounts())
    res["city"] = {"id": city, "zone": zones[city]}
    require_healthy(net)
    tip = require_single_tip(net, "start", timeout=60)
    if tip["height"] != 0:
        raise Fail(f"the scenario starts from a clean genesis: the network is at height {tip['height']}, not 0 (down.sh, then up.sh)")
    say(f"  the young city is {city} ({zones[city]}), spilled to by the Foundation in none of epochs 0..{YC_PARTITION_EPOCH + 2}")
    replay = Replay(EPOCH_LEN, FIRST_RELEASE_DEPTH_LOCALNET)
    wdir = A.RUN / "wallets" / f"story-11-2-{time.strftime('%Y%m%dT%H%M%S')}"
    wdir.mkdir(parents=True, exist_ok=True)
    steps: list[dict] = res.setdefault("steps", [])
    maxima: dict[int, int] = {}
    fee = FEE_PRICE * YC_AWARD_WIRE

    def advance_to(h: int, what: str) -> dict:
        t = require_single_tip(net, what, timeout=a.settle)
        if t["height"] > h:
            raise Fail(f"{what}: the network is at {t['height']}, past the planned height {h}")
        n = h - t["height"]
        if n:
            rows = mine(net, miner, n)
            if len(rows) != n:
                raise Fail(f"{what}: agc_miner printed {len(rows)} of {n} blocks")
            t = require_single_tip(net, what, timeout=a.settle, want=rows[-1]["hash"])
        if t["height"] != h:
            raise Fail(f"{what}: the network is at {t['height']}, expected {h} (something else is mining?)")
        return t

    def offer(label: str, total: int, expiry: int, node: int) -> dict:
        return pay("award", "--city", str(city), "--total", str(total), "--schedule", "10000", "--expiry-epoch", str(expiry),
                   "--out", str(wdir / f"{label}.json"), "--node", grpc_of(net, node))

    def check_counters(height: int, what: str, table: dict) -> None:
        """The city's counters equal the model's, AND the award table (the nodes' agreed one) holds exactly the awards the replay registered:
        an award only encumbers, it moves neither counter, so the counters alone cannot tell a lost award from a kept one."""
        st = replay.state(height)
        live, rows = expected_award_table(st)
        require_award_shape(table, f"{what}: the registered awards", live=live, rows=rows)
        want = st["counter"].get(city, (0, 0))
        got = city_accounts(net, city)
        if len(got) != net.n:
            raise Fail(f"{what}: city {city}'s counters were read from {len(got)} of {net.n} nodes")
        bad = {i: v for i, v in got.items() if v != want}
        if bad:
            raise Fail(f"{what}: city {city}'s (demurrage_in, outflow) differ from the model's {want} on nodes {bad}")

    def edge(epoch: int, h: int, node: int, label: str, others: tuple[int, ...] = ()) -> int:
        """The cap to the unit at the block of height `h`: the model's largest award is accepted, one unit more is refused (by the cap) by
        `node` and by every node in `others`; returns the model's largest."""
        t = require_single_tip(net, f"before {label}", timeout=a.settle)
        if t["height"] != h - 1 or h % EPOCH_LEN == 0:
            raise Fail(f"{label}: the tip is {t['height']}, expected {h - 1} (and the block of height {h} must not open an epoch)")
        tmax = replay.probe(city, h, YC_AWARD_WIRE)
        require_claimable(tmax, label)
        maxima[epoch] = tmax
        for n_ in (node, *others):
            require_cap_refusal(offer(f"{label}-over-n{n_}", tmax + 1, epoch + 5, n_), f"{label}: an award one unit above the model's largest ({tmax + 1}) offered to node {n_}")
        replay.refuse(h, f"award {city} {tmax + 1} {epoch + 5} {YC_AWARD_WIRE} {label}-over 10000")
        ok = offer(label, tmax, epoch + 5, node)
        item_accepted(ok, f"{label}: the model's largest award {tmax}")
        if ok["wire_bytes"] != YC_AWARD_WIRE:
            raise Fail(f"{label}: {ok['wire_bytes']} B on the wire, expected {YC_AWARD_WIRE}")
        replay.add(f"at {h} award {city} {tmax} {epoch + 5} {YC_AWARD_WIRE} {label} 10000")
        return tmax

    def land(h: int, label: str) -> None:
        blk = mine_item_block(net, miner, a.settle, f"the block that registers {label}")
        if blk["height"] != h:
            raise Fail(f"{label}: registered at {blk['height']}, planned {h}")
        table = require_awards_agree(awards_on_all(net), h, f"after {label}")
        check_counters(h, f"after {label}", table)

    # ---- (b) a young city: epoch 1. The first block of the epoch carries nothing; the award goes into the next.
    advance_to(EPOCH_LEN, "to epoch 1")
    h = EPOCH_LEN + 1
    tmax = edge(1, h, miner, "e1")
    if tmax + fee != YC_FIRST_EPOCH_CAP:
        raise Fail(f"epoch 1: the model's largest award {tmax} plus its fee {fee} is {tmax + fee}, not the documented first-epoch cap {YC_FIRST_EPOCH_CAP} (33.33 AGC)")
    land(h, "the largest award of epoch 1")
    # the cap is spent: even the 1 AGC minimum is refused in the same epoch, by every node the harness asks
    tip = require_single_tip(net, "epoch 1 after the edge award", timeout=a.settle)
    nxt = tip["height"] + 1
    if replay.probe(city, nxt, YC_AWARD_WIRE) != 0:
        raise Fail("the model says the city can still claim in epoch 1 after the largest award: the cap is cumulative per epoch")
    require_cap_refusal(offer("e1-minimum", MIN_AWARD_TOTAL, 6, miner), "epoch 1: a 1 AGC award after the cap is spent")
    replay.refuse(nxt, f"award {city} {MIN_AWARD_TOTAL} 6 {YC_AWARD_WIRE} e1-minimum 10000")
    steps.append({"step": "(b) a young city: the largest award in epoch 1", "height": h, "largest": tmax, "fee": fee, "cap": tmax + fee, "refused_at": tmax + 1})
    say(f"  (b) epoch 1: {tmax} accepted (+ its {fee}-unit fee = {tmax + fee}, the 33.33 AGC cap), {tmax + 1} refused by the cap, then even 1 AGC refused (cap spent); the model and all {net.n} nodes agree")

    # ---- (c) the ramp, (d) the city claims the maximum every epoch
    for e in range(2, YC_LONG_LAST + 1):
        advance_to(EPOCH_LEN * e, f"to epoch {e}")
        h = EPOCH_LEN * e + 1
        m = edge(e, h, miner, f"e{e}")
        land(h, f"the largest award of epoch {e}")
        steps.append({"step": "ramp" if e <= YC_RAMP_LAST else "claim the maximum every epoch", "epoch": e, "height": h, "largest": m})
        say(f"  epoch {e}: largest award {m / COIN:,.9f} AGC accepted, one unit more refused (the model's figure, on all {net.n} nodes)")
    check_ramp(maxima)
    res["largest_by_epoch"] = {str(e): m for e, m in sorted(maxima.items())}
    say(f"  (c) the ramp grows epoch by epoch ({maxima[1] / COIN:.3f} -> {maxima[YC_RAMP_LAST] / COIN:.3f} AGC over epochs 1..{YC_RAMP_LAST}), below one epoch's entitlement; "
        f"(d) claiming the model's maximum in every one of {YC_LONG_LAST} epochs, the city is never emptied (smallest largest-award {min(maxima.values()) / COIN:.3f} AGC)")

    # ---- (e) a partition across an epoch boundary: B carries the award, A does not; after the heal one tip and one cap
    h0 = EPOCH_LEN * YC_PARTITION_EPOCH + 7
    advance_to(h0, "to the partition point")
    hb = h0 + 1                                     # the first block either half mines
    epoch_e = YC_PARTITION_EPOCH
    holder: dict = {}

    def offer_to_b() -> None:
        tmax_b = replay.probe(city, hb, YC_AWARD_WIRE)
        require_claimable(tmax_b, "the partition award")
        maxima[epoch_e] = tmax_b
        require_cap_refusal(offer("part-over", tmax_b + 1, epoch_e + 5, mb), f"the partition award one unit above the cap ({tmax_b + 1}), offered to half B's miner")
        replay.refuse(hb, f"award {city} {tmax_b + 1} {epoch_e + 5} {YC_AWARD_WIRE} part-over 10000")
        item_accepted(offer("part", tmax_b, epoch_e + 5, mb), "the largest award, offered to half B's miner once the partition stands")
        replay.add(f"at {hb} award {city} {tmax_b} {epoch_e + 5} {YC_AWARD_WIRE} part 10000")
        holder["tmax_b"] = tmax_b

    pdata: dict = {}
    b = argparse.Namespace(**{**vars(a), "blocks_a": 3, "blocks_b": 5, "on_partitioned": offer_to_b})
    say(f"young-city-cap partition: fork at height {h0}, A mines 3 and B mines 5 (both cross the epoch boundary at {EPOCH_LEN * (YC_PARTITION_EPOCH + 1)}); "
        f"the largest award is offered to half B's miner (node {mb}) once the partition stands")
    cmd_partition_heal(b, net, pdata)
    if "tmax_b" not in holder:
        raise Fail("the partition's award was never offered: the hook did not run")
    res["partition"] = pdata
    tip = require_single_tip(net, "after the heal", timeout=a.settle)
    table = require_awards_agree(awards_on_all(net), tip["height"], "after the heal")
    check_counters(tip["height"], "after the heal (B's chain carries the award; every node, A's included, holds the model's award table and counters)", table)
    say(f"  healed onto B's chain at height {tip['height']}: the award that only B carried is in every node's award table (the model's count), and every node's counters equal the model's "
        f"(an award encumbers, it moves no counter)")
    h2 = tip["height"] + 1
    if (tip["height"] + 1) // EPOCH_LEN <= YC_PARTITION_EPOCH or h2 % EPOCH_LEN == 0:
        raise Fail(f"the healed tip {tip['height']} is not inside the epoch after the boundary: the run did not cross it")
    epoch2 = h2 // EPOCH_LEN
    # one cap: a node of each half refuses one unit over the model's largest, then the largest is accepted
    t2 = edge(epoch2, h2, ma, f"post-heal-e{epoch2}", others=(mb,))
    land(h2, f"the largest award after the heal (epoch {epoch2})")
    check_ramp(maxima)
    steps.append({"step": "(e) partition across an epoch boundary", "fork_height": h0, "award_in_B_only": holder["tmax_b"], "healed_tip": tip["height"],
                  "post_heal_largest": t2, "epoch": epoch2})
    say(f"  (e) after the heal epoch {epoch2}'s cap is one cap: a node of each half refuses {t2 + 1}, the largest {t2} is accepted; the model and all {net.n} nodes agree")
    res["events"] = replay.lines
    res["agreement"] = agreement_at_every_height(net)
    require_healthy(net)
    res["legacy_tips_after"] = require_legacy_unmoved(net)
    res["not_shown"] = {"proof_of_work": "localnet difficulty is 1: the miner does no hashing",
                        "propagation": "loopback: agreement is shown, how a block travels a real network is not",
                        "zero_income": "a city with NO income needs a Foundation decision item (Epic 10, not built): (d) claims the maximum every epoch of a city whose income never stops",
                        "over_cap_block": "the over-cap refusal is shown at admission only: no block carrying an over-cap award is offered to a node (block validity is the node's unit tests' job)",
                        "available": "no node read exposes a city's `available`; the cap is exercised to the unit by the accept/refuse edge and the counters",
                        "i9": "nothing here clears I-9: the circuit and the award format are [CANDIDATE]"}
    say(f"  all {net.n} nodes agree at every height 0..{res['agreement']['tip_height']}; every engine healthy; negative control: {legacy_verdict(res['legacy_tips_after'])}")


# --------------------------------------------------------------------------------------------------------------
# prune (Story 6.4, D-224): one archive and nine pruned nodes; the floor; a fresh node syncs from the archive
# --------------------------------------------------------------------------------------------------------------
def kept_listing(net: A.Net, i: int) -> dict:
    """What node i's `agc_blocks` directory holds: the heights of whole blocks and of pruned records, and the bytes of each kind."""
    d = kept_blocks_of(net, i)
    full = {int(p.stem): p.stat().st_size for p in d.glob("*.agcblock")}
    pruned = {int(p.stem): p.stat().st_size for p in d.glob("*.agcpruned")}
    return {"full": full, "pruned": pruned}


def require_listing(net: A.Net, i: int, tip: int, archive: bool, what: str) -> dict:
    """An archive holds blocks 1..tip whole and no record. A pruned node holds a record for every height below the floor (tip - REWIND) and a
    whole block from the floor up: nothing at or above the floor pruned, nothing below it still whole, no height missing."""
    got = kept_listing(net, i)
    full, pruned = got["full"], got["pruned"]
    floor = max(tip - REWIND, 0) if tip >= RETENTION else 0
    if archive:
        if set(full) != set(range(1, tip + 1)) or pruned:
            raise Fail(f"{what}: the archive node {i} holds {len(full)} whole blocks and {len(pruned)} records for a tip of {tip}")
    else:
        want_full, want_pruned = set(range(max(floor, 1), tip + 1)), set(range(1, floor))
        if set(full) != want_full or set(pruned) != want_pruned:
            bad_full = sorted(set(full) ^ want_full)[:5]
            bad_pruned = sorted(set(pruned) ^ want_pruned)[:5]
            raise Fail(f"{what}: pruned node {i} at tip {tip} (floor {floor}) disagrees with the floor: whole blocks differ at {bad_full}, records at {bad_pruned}")
    return {"floor": floor, "whole": len(full), "records": len(pruned), "whole_bytes": sum(full.values()), "record_bytes": sum(pruned.values())}


# The node's own log line for a peer that refused (`report_error` in agc_peer_sync.rs): "peer X: it prunes below N (a pruning peer: ...)"
PRUNED_REFUSAL = re.compile(r"[^\n]*it prunes below \d+[^\n]*")


def refusals_said(refusals: list[str]) -> str:
    """What the fresh node's sync shows about pruned peers. It may meet the archive first, which is no fault, but then nothing was shown of a refusal."""
    if not refusals:
        return "a pruned peer's refusal: NOT SHOWN (no pruned peer was asked before the archive)"
    return f"{len(refusals)} refusals of pruned peers logged"


@ends_on_liveness("prune")
def cmd_prune(a: argparse.Namespace, net: A.Net, res: dict) -> None:
    archive = a.miner
    if net.n < 3 or not 0 <= archive < net.n:
        raise Fail("prune needs a network of at least three nodes and --miner naming the archive node")
    for i in range(net.n):
        text = (Path(net.nodes[i]["dir"]) / "start.sh").read_text()
        if ("--prune-proofs" in text) != (i != archive):
            raise Fail(f"node {i}'s start.sh {'lacks' if i != archive else 'carries'} --prune-proofs: start the network with `up.sh --prune "
                       f"{','.join(str(k) for k in range(net.n) if k != archive)}`")
    say(f"prune: node {archive} is the archive, nodes {[i for i in range(net.n) if i != archive]} prune proofs; a real payment, then the chain to {a.target}, then a fresh node")
    res["node_constants"] = require_node_constants()
    require_healthy(net)
    res["start"] = require_single_tip(net, "start", timeout=60)
    if a.only_fresh:
        # A repeat of the last step on a network a full run already left past the floor.
        if res["start"]["height"] < RETENTION:
            raise Fail(f"--only-fresh needs a network already past the floor (tip >= {RETENTION}); it is at {res['start']['height']}")
        tip = res["start"]
        hp = p0 = wdir = wb = None
        _prune_fresh_node(a, net, res, archive, tip)
        return
    if res["start"]["height"] != 0:
        raise Fail(f"prune needs a clean genesis; the network is at {res['start']['height']} (up.sh again)")

    # ---- a REAL payment, mined early (it is the proof the floor will have to drop)
    stamp = time.strftime("%Y%m%dT%H%M%S")
    wdir = A.RUN / "wallets" / f"story-6-4-{stamp}"
    wa, wb = wdir / "a.agcw", wdir / "b.agcw"
    ka, kb = pay("new", "--wallet", str(wa)), pay("new", "--wallet", str(wb))
    tag = "33" * 32
    fund = mine(net, archive, a.fund, coinbase=(ka["pk"], tag))
    if len(fund) != a.fund:
        raise Fail(f"agc_miner printed {len(fund)} of {a.fund} funding blocks")
    last_fund = fund[-1]["height"]
    want_tip = filler_target(last_fund)
    tip = agc_tip(net, archive)
    if want_tip > tip["height"]:
        mine(net, archive, want_tip - tip["height"])
    tip = require_single_tip(net, "after funding", timeout=a.settle)
    built = pay("build", "--wallet", str(wa), "--to-wallet", str(wb), "--amount", str(100 * 10**9), "--city", str(CITY),
                "--kept-blocks", str(kept_blocks_of(net, archive)), "--tip-height", str(tip["height"]), "--tip-hash", tip["hash"],
                "--out-dir", str(wdir), "--count", "1")
    p0 = built["payments"][0]
    sub = pay("submit", "--payment", p0["file"], "--node", grpc_of(net, archive))
    if sub.get("result") != "accepted":
        raise Fail(f"node {archive} did not accept a real payment: {sub}")
    block = mine(net, archive, 1)[0]
    hp = block["height"]
    require_single_tip(net, "after the payment's block", timeout=a.settle, want=block["hash"])
    st = status_on_all(net, p0["file"])
    require_included_everywhere(st, hp, "this", net.n)
    say(f"  a REAL payment ({p0['wire_bytes']} B on the wire) mined in block {hp} and spent on all {net.n} nodes")
    res["payment"] = {"height": hp, "wire_bytes": p0["wire_bytes"], "nullifier": p0["nullifier"]}

    # ---- mine past the floor, 100 at a time, one tip each time
    cur = hp
    t0 = time.monotonic()
    while cur < a.target:
        n = min(100, a.target - cur)
        rows = mine(net, archive, n)
        if len(rows) != n:
            raise Fail(f"agc_miner printed {len(rows)} of {n} blocks at height {cur}")
        cur = rows[-1]["height"]
        require_single_tip(net, f"at height {cur}", timeout=a.settle, want=rows[-1]["hash"])
    tip = require_single_tip(net, "at the target", timeout=a.settle)
    require_healthy(net)
    res["mined"] = {"tip": tip["height"], "seconds": round(time.monotonic() - t0, 1)}
    say(f"  tip {tip['height']} on all {net.n} nodes after {res['mined']['seconds']} s; floor {max(tip['height'] - REWIND, 0)}")
    mark_mass_mining_done(net)

    # ---- every node holds exactly what its role says
    listings = {i: require_listing(net, i, tip["height"], i == archive, "at the target") for i in range(net.n)}
    other = next(i for i in range(net.n) if i != archive)
    arch_size = kept_listing(net, archive)["full"][hp]
    pr = kept_listing(net, other)["pruned"].get(hp)
    if pr is None:
        raise Fail(f"block {hp} (the real payment's) is not a pruned record on node {other}: the floor is {listings[other]['floor']}")
    # A block here is a header, a coinbase and one payment: the payment is 751 B whole and 271 B pruned (32 B H(proof) + the 239 B statement; a first payment,
    # flag 1, is 1,551 B whole and 1,071 B pruned, the 800 B trailer kept; Story 24.7a, D-907): either way the proof less the H(proof) is 480 B. Story 15.2 (DW-107): the record also drops the header's `pow_data` (L bytes, its u32 length prefix at
    # offset 115 of the borsh header: version 2, height 8, prev_hash 32, timestamp 8, note_root 32, body_root 32, algo 1) for its 32 B digest, and the
    # whole file's 127 B + L header becomes 8 B magic + 155 B: the whole difference is 480 + L - 36.
    whole_path = kept_blocks_of(net, archive) / f"{hp:020}.agcblock"
    if not whole_path.exists():
        raise Fail(f"no whole kept block file for height {hp} on archive node {archive}")
    whole = whole_path.read_bytes()
    if len(whole) < 119:
        raise Fail(f"block {hp} is {len(whole)} B whole: too short to carry the pow_data length")
    pow_len = int.from_bytes(whole[115:119], "little")
    proof_bytes = 512      # the proof, the tail of every payment (`agc_plonk_verifier::PROOF_LEN`; wire_pair.rs; `agc_node --print-constants` does not print it); a pruned record keeps 32 B of it
    expect = (proof_bytes - 32) + pow_len - 36
    if arch_size - pr != expect:
        raise Fail(f"the real payment's block is {arch_size} B whole and {pr} B pruned: the difference should be {expect} B "
                   f"({proof_bytes} - 32, plus the {pow_len} B pow_data less 36 B)")
    res["pow_data_bytes"] = pow_len
    res["listings"] = {str(i): v for i, v in listings.items()}
    res["real_payment_block"] = {"height": hp, "whole_bytes": arch_size, "pruned_bytes": pr, "saved": arch_size - pr}
    say(f"  node {archive} holds blocks 1..{tip['height']} whole; each pruned node holds records below {listings[other]['floor']} and whole blocks from it up; "
        f"block {hp}: {arch_size} B whole, {pr} B pruned")

    # ---- the wallet scans THROUGH a pruned node, below the floor
    amount = 100 * 10**9
    scans: dict[int, dict] = {}
    for i in (archive, other):
        copy = wdir / f"b-route-node{i}.agcw"
        shutil.copyfile(wb, copy)
        scans[i] = pay("scan", "--wallet", str(copy), "--node", grpc_of(net, i))
    require_found_payment(scans, p0["recipient_commitment"], amount, "B's payment, read below the floor")
    res["scan_below_floor"] = {"nodes": sorted(scans), "leaf_index": scans[other]["notes"][0]["leaf_index"], "blocks_scanned": scans[other]["blocks_scanned"]}
    say(f"  B's own scan through pruned node {other} finds the {amount // 10**9}-coin note in block {hp}, below the floor: the ciphertext came from the kept statement")

    _prune_fresh_node(a, net, res, archive, tip)
    mine_spaced(a, net, res, archive)


def _prune_fresh_node(a: argparse.Namespace, net: A.Net, res: dict, archive: int, tip: dict) -> None:
    """A node whose data is WIPED starts among one archive and the pruned nodes, SEEDED FROM A PRUNED NODE (`--seed-node`: every node's default seed is
    node 0, the archive, which would hide the refusal). It must reach the tip with every block verified by its own engine."""
    victim = a.node if a.node is not None else net.n - 1
    if victim == archive:
        raise Fail("--node must name a pruned node")
    seed = a.seed_node if a.seed_node is not None else next(i for i in range(net.n) if i not in (archive, victim))
    if seed in (archive, victim) or not 0 <= seed < net.n:
        raise Fail("--seed-node must name a pruned node other than the one being wiped")
    start_sh = Path(net.nodes[victim]["dir"]) / "start.sh"
    text = start_sh.read_text()
    new_seed = f"{net.nodes[seed]['pk']}::/ip4/127.0.0.1/tcp/{net.nodes[seed]['p2p']}"
    if "peer_seeds=" not in text:
        raise Fail(f"{start_sh} names no seed to replace")
    new_text, replaced = re.subn(r"peer_seeds=[0-9a-f]{64}::/ip4/127\.0\.0\.1/tcp/\d+", f"peer_seeds={new_seed}", text)
    if replaced != 1:
        raise Fail(f"{start_sh}: the seed was not replaced ({replaced} matches), so the run would not be seeded from a pruned node")
    start_sh.write_text(new_text)
    # The node's FILE log carries the `info` line a pruning peer's refusal earns (the console pane shows warnings only); it survives the wipe of `data`.
    log = Path(net.nodes[victim]["dir"]) / "localnet" / "log" / "base_node" / "base_layer.log"
    log_before = log.stat().st_size if log.exists() else 0
    pid = A.kill_node(net, victim)
    data = Path(net.nodes[victim]["dir"]) / "localnet" / "data"
    if not data.is_dir():
        raise Fail(f"node {victim}'s data directory {data} is not where the harness expects it")
    shutil.rmtree(data)
    say(f"  node {victim} (pid {pid}) killed and its data WIPED, seeded from PRUNED node {seed}: it starts as a fresh node among 1 archive and {net.n - 2} pruned peers")
    A.start_node(net, victim)
    t1 = time.monotonic()
    # Story 16.31 (L3): `--sync-timeout` is an OUTER limit. The pass condition is liveness L3's bound (3x the slowest recorded passing run), judged at the leg's end;
    # a wiped node that never syncs ends the leg on the checks at once, so a red names L3 (and L1, L4 where they fail too), not "nodes did not settle".
    ok_, tips_, waited_ = wait_single_tip(net, timeout=a.sync_timeout, want=tip["hash"])
    LEG_INPUT.setdefault("prune", {})["l3"] = {"victim": victim, "synced_s": waited_ if ok_ else None, "reached": ok_, **production_l3_bound(a)}
    if not ok_:
        res["fresh_node"] = {"node": victim, "seeded_from": seed, "synced_s": None, "tips": fmt(tips_)}
        end_leg(a, net, "prune")     # raises, naming each failed check
        raise Fail(f"the wiped node {victim} did not reach the tip within the outer {a.sync_timeout:.0f}s limit: {fmt(tips_)}")
    fin = require_single_tip(net, "after the fresh node synced", timeout=a.sync_timeout, want=tip["hash"])
    res["fresh_node"] = {"node": victim, "seeded_from": seed, "synced_s": round(waited_, 1), "tip": {"height": fin["height"], "hash": fin["hash"]}}
    require_healthy(net)
    res["agreement"] = agreement_at_every_height(net)
    res["fresh_node"]["listing"] = require_listing(net, victim, fin["height"], False, "the fresh node")
    text = log.read_bytes()[log_before:].decode(errors="replace") if log.exists() else ""
    if not log.exists():
        raise Fail(f"{log} is missing: the refusal check would pass vacuously")
    refusals = PRUNED_REFUSAL.findall(text)
    res["fresh_node"]["pruned_refusals_logged"] = len(refusals)
    res["fresh_node"]["pruned_refusal_shown"] = bool(refusals)
    res["fresh_node"]["first_refusal"] = refusals[0][:300] if refusals else None
    banned = [m[:200] for m in re.findall(r"[^\n]*(?:banned for|BanPolicy|ban started)[^\n]*", text)]
    res["fresh_node"]["ban_lines"] = banned[:5]
    if banned:
        raise Fail(f"a pruned peer's honest refusal must never ban anyone, but the fresh node logged: {banned[0]}")
    say(f"  node {victim} reached the tip {fin['height']} in {res['fresh_node']['synced_s']} s, every block verified by its own engine; "
        f"{refusals_said(refusals)}; {len(banned)} ban lines; {res['agreement']['headers_compared']} hashes compared, all equal")
    # Spaced like the blocks that end the leg: this is after the mass mining, so L6 judges it. Two blocks at once to nine peers are 18 sends, and a node has
    # 16 in flight at most, so without the pause the leg made the skips it then failed on.
    more = mine(net, victim, 2, pause_ms=LV.PACED_PAUSE_MS)
    if len(more) < 2:
        raise Fail(f"the fresh node {victim} mined only {len(more)} of 2 blocks")
    require_single_tip(net, "after the fresh node mined", timeout=60, want=more[-1]["hash"])
    require_healthy(net)
    res["legacy_tips_after"] = require_legacy_unmoved(net)
    say("  the fresh node mined 2 blocks that reached every node")


# --------------------------------------------------------------------------------------------------------------
# term-boundary (Story 10.7, D-208, D-211, D-215): the Foundation's TERM DECISION on ten processes. A 300-epoch term is 3,000 blocks at the
# LocalNet epoch of 10 (by configuration; the consensus constant is asserted unchanged), so the FIRST boundary (epoch 300) is reachable.
# AGREEMENT is the claim, never a rate and never propagation: loopback proves agreement, not propagation. Two legs, EACH from a CLEAN genesis
# (a term has one decision: a network that has crossed a boundary cannot cross it again):
#   undecided  scenario (a): no decision, every node applies the genesis schedule across the boundary
#   decided    scenarios (b)-(h) (see the module docstring)
# Every expected figure is `term_schedule`'s (reference/phase1-math, `phase1_math::entitlement`): this script keeps no copy of the rule.
# --------------------------------------------------------------------------------------------------------------
PHASE1_LIB = A.PHASE1_MATH / "src" / "lib.rs"
TB_DORMANT, TB_LIFTED, TB_AWARD_CITY, TB_INFLIGHT = 5, 9, AWARD_CITY, 13     # removed / named then un-named / has an award, never named / award in flight when named
TB_DOWN, TB_UP = 0, 1                                                          # re-rated in both revisions
TB_MASS_FIRST = 100                                                            # cities TB_MASS_FIRST .. +mass-1 are each re-rated by revision 2 (a decision of several chunks)
TB_ADDED = ROSTER_LEN                                                          # the first added city (ids are sequential from CITY_COUNT)
TB_SEED = b"agc-story-10-7-added-city-key-seed"                                # a PUBLISHED, worthless seed: the added city's key on a private network
TB_CONTROLS = [2, 3, 800, 20_000, 28_413]                                      # never named: the genesis schedule across the boundary, equal to the model


def term_constants() -> dict[str, int]:
    """The term constants, read from the node (`--print-constants`; the node's value is the model's, one definition site in code), never typed here."""
    names = ("DECISION_TERM_EPOCHS", "DECISION_NOTICE_EPOCHS", "REMOVAL_WINDOW_EPOCHS", "TERM_CHUNKS_PER_BLOCK")
    return dict(zip(names, LV.need(K, *names)))


def model_term(decision: Path | None, boundary: int, epoch: int, cities: list[int], skip: tuple[int, ...] = ()) -> dict[int, dict[str, int]]:
    """`phase1_math::entitlement` of each city at `epoch` under the decision file (None or empty: the genesis schedule), through the
    `term_schedule` bin: {city: {"entitlement": int, "genesis_annual": int}}."""
    cmd = ["cargo", "run", "--quiet", "--release", "--locked", "--manifest-path", str(A.PHASE1_MATH / "Cargo.toml"), "--bin", "term_schedule", "--",
           "--boundary", str(boundary), "--epoch", str(epoch), "--cities", ",".join(map(str, cities))]
    if decision is not None:
        cmd += ["--decision", str(decision)]
    if skip:
        cmd += ["--skip-removals", ",".join(map(str, skip))]
    r = subprocess.run(cmd, capture_output=True, text=True, timeout=600)
    if r.returncode != 0:
        raise Fail(f"reference/phase1-math term_schedule failed: {r.stderr.strip()[-300:]}")
    rows = json.loads(r.stdout.strip().splitlines()[-1])["cities"]
    return {int(c): {k: int(v) for k, v in row.items()} for c, row in rows.items()}


def pay_try(*args: str) -> subprocess.CompletedProcess:
    """The wallet tool, without raising: for a read whose REFUSAL is the expected answer."""
    return subprocess.run([str(PAY), *args], capture_output=True, text=True, timeout=900)


def accounts_on(net: A.Net, nodes: list[int], cities: list[int]) -> dict[int, dict[int, dict]]:
    """node -> city -> {demurrage_in, outflow, available}, over gRPC (GetAgcCityCounter), every node asked at most READ_PER_NODE at once."""
    jobs = [(i, c) for c in cities for i in nodes]
    gates = {i: threading.Semaphore(READ_PER_NODE) for i in nodes}

    def one(ic: tuple[int, int]) -> dict:
        i, c = ic
        with gates[i]:
            r = pay("counter", "--city", str(c), "--node", grpc_of(net, i))
        if "available" not in r:
            raise Fail(f"node {i} city {c}: the counter read has no `available` (an agc_pay or node that predates Story 11.3)")
        return {"demurrage_in": int(r["demurrage_in"]), "outflow": int(r["outflow"]), "available": int(r["available"])}

    with cf.ThreadPoolExecutor(max_workers=min(READ_WORKERS, READ_PER_NODE * len(nodes))) as ex:
        vals = list(ex.map(one, jobs))
    out: dict[int, dict[int, dict]] = {i: {} for i in nodes}
    for (i, c), v in zip(jobs, vals):
        out[i][c] = v
    return out


def term_on(net: A.Net, nodes: list[int], cities: list[int]) -> dict[int, dict]:
    """node -> the node's `GetAgcTerm` (agc_pay term), with each of `cities`' own standing under key "cities"."""
    def one(i: int) -> dict:
        v = pay("term", "--node", grpc_of(net, i))
        v["cities"] = {str(c): pay("term", "--node", grpc_of(net, i), "--city", str(c))["city"] for c in cities}
        return v

    with cf.ThreadPoolExecutor(max_workers=min(READ_WORKERS, len(nodes))) as ex:
        return dict(zip(nodes, ex.map(one, nodes)))


def require_term_agree(net: A.Net, what: str, cities: list[int], nodes: list[int] | None = None, ignore_height: bool = False) -> dict:
    """The term state (tip, term, the seal and its chunk count, the named and removed cities, each of `cities`' rate and flags) is the SAME
    on every node of `nodes`; returns it. `ignore_height`: compare two halves that stand at different heights of the same epoch."""
    nodes = list(range(net.n)) if nodes is None else nodes
    reads = term_on(net, nodes, cities)

    def key(v: dict) -> str:
        v = dict(v)
        if ignore_height:
            v.pop("tip_height", None)
        return json.dumps(v, sort_keys=True)

    keys = {i: key(v) for i, v in reads.items()}
    if len(set(keys.values())) != 1:
        first = next(iter(keys.values()))
        odd = {i: reads[i] for i, k in keys.items() if k != first}
        raise Fail(f"{what}: the nodes disagree about the term state; node(s) {sorted(odd)} differ, e.g. {json.dumps(next(iter(odd.values())), sort_keys=True)[:500]} vs {first[:500]}")
    return next(iter(reads.values()))


def require_model_entitlements(net: A.Net, what: str, decision: Path | None, boundary: int, cities: list[int], skip: tuple[int, ...] = ()) -> dict:
    """One tip; on EVERY node each city's counters are identical and its entitlement, read back as `available - demurrage_in + outflow`
    (no award touches these cities), equals `phase1_math::entitlement` at the tip's epoch under the decision."""
    tip = require_single_tip(net, what, timeout=120)
    epoch = tip["height"] // EPOCH_LEN
    got = accounts_on(net, list(range(net.n)), cities)
    ref = got[0]
    for i, row in got.items():
        if row != ref:
            bad = [(c, row[c], ref[c]) for c in cities if row[c] != ref[c]]
            raise Fail(f"{what}: node {i} reads different counters than node 0: {bad[:3]}")
    model = model_term(decision, boundary, epoch, cities, skip)
    bad = []
    for c in cities:
        r = ref[c]
        if r["outflow"] != 0:
            raise Fail(f"{what}: city {c} has an outflow ({r['outflow']}): it is not a clean entitlement control")
        observed = r["available"] - r["demurrage_in"] + r["outflow"]
        if observed != model[c]["entitlement"]:
            bad.append((c, observed, model[c]["entitlement"]))
    if bad:
        raise Fail(f"{what}: at epoch {epoch}, (city, entitlement the nodes hold, entitlement the model says): {bad[:5]}")
    return {"tip": tip["height"], "epoch": epoch, "cities": len(cities), "nodes_identical": net.n}


def mine_to(net: A.Net, miner: int, target: int, settle: float, what: str, step: int = 50) -> dict:
    """Mine from the current tip to exactly `target`, `step` blocks at a time, waiting for one tip after each run."""
    tip = require_single_tip(net, f"before {what}", timeout=settle)
    if tip["height"] > target:
        raise Fail(f"{what}: the network is already at {tip['height']}, past {target}")
    last = 0
    while tip["height"] < target:
        n = min(step, target - tip["height"])
        rows = mine(net, miner, n)
        if len(rows) != n:
            raise Fail(f"{what}: agc_miner printed {len(rows)} of {n} blocks")
        tip = require_single_tip(net, f"{what} at {rows[-1]['height']}", timeout=settle, want=rows[-1]["hash"])
        if tip["height"] // 500 != last:
            last = tip["height"] // 500
            say(f"  ... height {tip['height']} (epoch {tip['height'] // EPOCH_LEN})")
    return tip


def tb_added_key() -> str:
    from cryptography.hazmat.primitives import serialization
    from cryptography.hazmat.primitives.asymmetric.ed25519 import Ed25519PrivateKey
    import hashlib
    seed = (TB_SEED + b"\0" * 32)[:32]
    ed = Ed25519PrivateKey.from_private_bytes(seed).public_key().public_bytes(serialization.Encoding.Raw, serialization.PublicFormat.Raw)
    # Story 23.3 (D-844): a city key is 64 bytes, `ed25519_pk (32) || slh_dsa_pk (32)`, and the halves must differ. The leg adds the city and never signs as it, so the
    # SLH-DSA half is a hash of the seed (a public key whose secret half nobody holds), enough for the node's admission rule.
    slh = hashlib.sha256(b"AGC/v1/term-boundary-added-key-slh" + seed).digest()
    return (ed + slh).hex()


def tb_decide(csv: Path, boundary: int, revision: int, out_dir: Path, node_grpc: str | None = None, unchecked: bool = False) -> dict:
    args = ["term-decide", "--boundary", str(boundary), "--revision", str(revision), "--entries", str(csv), "--out-dir", str(out_dir)]
    if node_grpc:
        args += ["--node", node_grpc]
    if unchecked:
        args += ["--unchecked"]
    return pay(*args)


def tb_offer(net: A.Net, f: Path, node: int) -> dict:
    return pay("term-offer", "--file", str(f), "--node", grpc_of(net, node))


def tb_offer_everywhere(net: A.Net, f: Path, what: str) -> dict:
    """The file offered to EVERY node: all must REFUSE it, in the same words (the verdict is a pure function of the chain, so nodes agree)."""
    with cf.ThreadPoolExecutor(max_workers=net.n) as ex:
        rs = list(ex.map(lambda i: tb_offer(net, f, i), range(net.n)))
    accepted = [i for i, r in enumerate(rs) if r.get("result") != "rejected"]
    if accepted:
        raise Fail(f"{what}: node(s) {accepted} did not refuse it: {rs[accepted[0]]}")
    reasons = {r.get("reason") for r in rs}
    if len(reasons) != 1:
        raise Fail(f"{what}: the nodes refused it in different words: {sorted(map(str, reasons))}")
    return {"refused_by": net.n, "code": rs[0].get("code"), "reason": rs[0].get("reason")}


def tb_item_block(net: A.Net, miner: int, submitter: int, files: list[Path], settle: float, wait: float, what: str) -> dict:
    """Offer `files` to `submitter` (a node that does NOT mine, so the items must be RELAYED), wait a bounded time, and mine ONE block at `miner`."""
    for f in files:
        item_accepted(tb_offer(net, f, submitter), f"{what}: {f.name}")
    time.sleep(wait)
    return mine_item_block(net, miner, settle, what)


def tb_payment_refusal(net: A.Net, wdir: Path, wa: Path, wb: Path, city: int, node: int, tip: dict, want: re.Pattern, what: str) -> dict:
    """Build a REAL payment that names `city` and offer it to two nodes: each must refuse it by name; nothing is spent."""
    built = pay("build", "--wallet", str(wa), "--to-wallet", str(wb), "--amount", str(100 * COIN), "--city", str(city), "--kept-blocks", str(kept_blocks_of(net, node)),
                "--tip-height", str(tip["height"]), "--tip-hash", tip["hash"], "--out-dir", str(wdir / f"pay-city{city}-{tip['height']}"), "--count", "1")
    p = built["payments"][0]
    verdicts = []
    for i in dict.fromkeys([node, net.n - 1]):
        r = pay("submit", "--payment", p["file"], "--node", grpc_of(net, i))
        reason = str(r.get("reason") or "").strip()
        if r.get("result") != "rejected" or not reason or not want.search(reason):
            raise Fail(f"{what}: node {i} answered {r}, expected a refusal with a non-empty reason matching {want.pattern!r}")
        verdicts.append({"node": i, "reason": r["reason"]})
    say(f"  {what}: refused by name on {len(verdicts)} nodes: {verdicts[0]['reason'][:160]!r}")
    return {"city": city, "epoch": p["epoch"], "verdicts": verdicts}


@ends_on_liveness("list-activation")
def cmd_list_activation(a: argparse.Namespace, net: A.Net, res: dict) -> None:
    """Story 18.18 (D-828, EA-11): the test-only seventh list (Story 17.21) activates at the height H the network was armed with, on ten nodes, across two SIGKILL restarts and
    a partition healed across H. Needs `AGC_LOCALNET_LIST7_HEIGHT=<H> AGC_CARGO_FLAGS="--features test-list7" up.sh --nodes 10 --build` (list_activation_e2e.py does it). The leg is
    `list_activation_e2e.run`; this wrapper is the decorator's place, so the leg ends on the six liveness checks."""
    import sys as _sys
    import list_activation_e2e
    list_activation_e2e.run(a, net, res, _sys.modules[__name__])


@ends_on_liveness("pow-legs")
def cmd_pow_legs(a: argparse.Namespace, net: A.Net, res: dict) -> None:
    """Story 19.17b (D-834, D-857 (d); DW-97, DW-1912): the five difficulty legs with real hashing on Story 19.13b's free-difficulty profile: six invalid blocks and the
    stamp pair (A), a withheld branch (B), a split past the cap above difficulty 1 (C), stamps at the median plus one and at the limit (D), the rise-cap leg (E). Needs a FRESH
    network from `AGC_LOCALNET_FREE_DIFFICULTY=1 AGC_CARGO_FLAGS="--features localnet-free-difficulty" up.sh --nodes 10 --monero regtest --build` and the forge
    (pow_legs.py does both). The legs are `pow_legs.run`; this wrapper is the decorator's place, so the run ends on the six liveness checks. WRITTEN, NOT yet run (OWED)."""
    import sys as _sys
    import pow_legs
    pow_legs.run(a, net, res, _sys.modules[__name__])


@ends_on_liveness("wallet-live")
def cmd_wallet_live(a: argparse.Namespace, net: A.Net, res: dict) -> None:
    """Story 21.28 (D-835; the AGC-16 ten-node cell): the REAL `agc-wallet` binary (never `agc_pay`) against ten live nodes: scan, send, `status` with a second node, the archive after depth,
    `sent`, `receipt` and `check-receipt`, a restore and `rescan`, the same through a node that prunes with a payment cap + 1 blocks deep, and a reorganisation under the wallet.
    Needs a FRESH network from `up.sh --nodes 10 --monero regtest --prune 1,2,3,4,5,6,7,8,9` (wallet_live.py does it). The leg is `wallet_live.run`; this wrapper is the decorator's
    place, so the leg ends on the six liveness checks. WRITTEN in the no-test window, NOT yet run (an internal planning record (not published))."""
    import sys as _sys
    import wallet_live
    wallet_live.run(a, net, res, _sys.modules[__name__])


@ends_on_liveness("term-boundary")
def cmd_term_boundary(a: argparse.Namespace, net: A.Net, res: dict) -> None:
    legs = {x.strip() for x in a.tb_legs.split(",") if x.strip()}
    if not legs or legs - {"undecided", "decided"}:
        raise Fail(f"--tb-legs {a.tb_legs!r}: one of undecided, decided (each needs a CLEAN genesis, so one per run)")
    if len(legs) != 1:
        raise Fail("--tb-legs: a term has one decision and a network crosses its first boundary once: run ONE leg per network")
    if net.n < 4:
        raise Fail("term-boundary needs at least four nodes (a partition into two halves, a restart)")
    require_one_of_one_signer(net, "the term decision")
    k = term_constants()
    boundary, notice, window = k["DECISION_TERM_EPOCHS"], k["DECISION_NOTICE_EPOCHS"], k["REMOVAL_WINDOW_EPOCHS"]
    require_epoch_constants()
    res["epoch_constant_unchanged"] = {"mainnet": 43_200, "testnet": 1_440, "localnet": EPOCH_LEN}
    res["term_constants"] = k
    require_healthy(net)
    tip = require_single_tip(net, "start", timeout=60)
    if tip["height"] != 0:
        raise Fail(f"term-boundary needs a FRESH network at height 0, not {tip['height']}: a boundary can be crossed once")
    if not PAY.exists() or b"AGC-LOCALNET-WORTHLESS-FDN-KEY" not in PAY.read_bytes():
        raise Fail(f"{PAY} carries no LocalNet Foundation signer: build it with `--features localnet-foundation-signer` (up.sh --build does for the bins; the example needs --examples)")
    say(f"term-boundary: {net.n} nodes, epoch {EPOCH_LEN} blocks by configuration, term {boundary} epochs = {boundary * EPOCH_LEN} blocks, leg {sorted(legs)}; AGREEMENT only, never a rate or propagation")
    if "undecided" in legs:
        _tb_undecided(a, net, res, boundary)
    else:
        _tb_decided(a, net, res, boundary, notice, window)
    res["agreement"] = agreement_at_every_height(net)
    require_healthy(net)
    res["legacy_tips_after"] = require_legacy_unmoved(net)
    say(f"  all {net.n} nodes agree at every height 0..{res['agreement']['tip_height']}; every engine healthy; negative control: {legacy_verdict(res['legacy_tips_after'])}")


def _tb_undecided(a, net, res, boundary: int) -> None:
    """Scenario (a): NO decision. Every node applies the genesis schedule across the boundary; no seal, nothing removed, the term turns over."""
    out = res.setdefault("undecided", {"checks": []})
    sample = [0, 1, 2, 3, TB_DORMANT, TB_LIFTED, 100, 799, 20_000, 28_413]
    for target in (100, boundary * EPOCH_LEN - 1, boundary * EPOCH_LEN, boundary * EPOCH_LEN + 1, boundary * EPOCH_LEN + 5 * EPOCH_LEN):
        tip = mine_to(net, a.miner, target, a.settle, f"mining to {target}")
        view = require_term_agree(net, f"undecided at {target}", sample)
        epoch = target // EPOCH_LEN
        if view["has_seal"] or view["named_for_removal"] or view["removed"]:
            raise Fail(f"undecided at {target}: the nodes hold a seal, a named or a removed city with no decision: {view}")
        if view["term"] != epoch // boundary or view["next_boundary"] != (epoch // boundary + 1) * boundary:
            raise Fail(f"undecided at {target}: term {view['term']} next boundary {view['next_boundary']} at epoch {epoch}")
        if any(r["source"] != 0 or r["removed"] for r in view["cities"].values()):
            raise Fail(f"undecided at {target}: a city's rate source is not the genesis schedule: {view['cities']}")
        ent = require_model_entitlements(net, f"undecided at {target}", None, boundary, sample)
        out["checks"].append({"height": target, "epoch": epoch, "term": view["term"], "entitlement": ent})
        say(f"  height {target} (epoch {epoch}, term {view['term']}): no seal, none removed, {len(sample)} cities' entitlement on all {net.n} nodes equals the genesis schedule")
    added = pay_try("counter", "--city", str(TB_ADDED), "--node", grpc_of(net, 0))
    out["city_past_the_roster_counter_read"] = {"exit": added.returncode, "stderr": added.stderr.strip()[-200:], "stdout": added.stdout.strip()[-200:]}
    say(f"  city {TB_ADDED} (past the roster; nobody added it): the counter read {'was refused' if added.returncode else 'answered'}")


def _tb_decided(a, net, res, boundary: int, notice: int, window: int) -> None:
    out = res.setdefault("decided", {})
    miner, settle = a.miner, a.settle
    submitter = (miner + net.n // 2) % net.n          # a node that does NOT mine: items it takes must be RELAYED to the miner
    wdir = A.RUN / "wallets" / f"story-10-7-{time.strftime('%Y%m%dT%H%M%S')}"
    wdir.mkdir(parents=True, exist_ok=True)
    wa, wb = wdir / "a.agcw", wdir / "b.agcw"
    ka, kb = pay("new", "--wallet", str(wa)), pay("new", "--wallet", str(wb))
    boundary_h = boundary * EPOCH_LEN
    seal_epoch_1, seal_epoch_2 = boundary - window + 1, boundary - notice - 4     # 277 (inside the removal window), 284 (before the cutoff, 288)
    cutoff_h = (boundary - notice + 1) * EPOCH_LEN                                # the first height after the cutoff epoch (2890)
    key = tb_added_key()
    mass = a.tb_mass
    mass_cities = list(range(TB_MASS_FIRST, TB_MASS_FIRST + mass))
    plain = sorted({TB_DOWN, TB_UP, *mass_cities[:1], mass_cities[1], mass_cities[mass // 2], mass_cities[-1], *TB_CONTROLS, TB_DORMANT, TB_LIFTED})
    genesis = model_term(None, boundary, 0, sorted({TB_DOWN, TB_UP, *mass_cities}))
    g = {c: genesis[c]["genesis_annual"] for c in genesis}
    g0 = g[TB_DOWN]
    # ---- the two revisions (decision files), and the refused ones
    rev1 = wdir / "rev1.csv"
    rev1.write_text(f"rate,{TB_DOWN},{g0 * 9 // 10}\nadd,{TB_ADDED},1,{g0 // 10},{key}\nremove,{TB_LIFTED},7,revision 1 names city {TB_LIFTED} so that revision 2 can lift it\n")
    rev2 = wdir / "rev2.csv"
    lines = [f"rate,{TB_DOWN},{g0 * 8 // 10}", f"rate,{TB_UP},{g[TB_UP] + g0 // 20}"] + [f"rate,{c},{g[c] - 1_000_000}" for c in mass_cities]
    lines += [f"add,{TB_ADDED},1,{g0 // 10},{key}", f"remove,{TB_DORMANT},3,dormant for the whole term: no outflow in 24 epochs",
              f"remove,{TB_INFLIGHT},3,an award in flight at the seal expires before the boundary"]
    rev2.write_text("\n".join(lines) + "\n")
    over = wdir / "over.csv"
    over.write_text(f"rate,{TB_DOWN},{g0 + 1}\n")           # ONE base unit over the ceiling
    early = wdir / "early.csv"
    early.write_text(f"remove,{TB_LIFTED},1,sealed before the removal window opens\n")
    res["decisions"] = {"genesis_annual_of_city_0": g0, "mass_rates": mass, "added_city": TB_ADDED, "added_key": key,
                        "removed": [TB_DORMANT, TB_INFLIGHT], "named_then_lifted": TB_LIFTED}
    # ---- fund wallet A with three coinbases now: the spend scenarios (f), (e) build a REAL payment 3,000 blocks later
    fund = mine(net, miner, 3, coinbase=(ka["pk"], "33" * 32))
    if len(fund) != 3:
        raise Fail(f"agc_miner printed {len(fund)} of 3 funding blocks")
    require_single_tip(net, "after funding", timeout=settle, want=fund[-1]["hash"])
    # ---- (genesis part of (a)) a first look at epoch 10: nothing is decided, the genesis schedule holds
    mine_to(net, miner, 100, settle, "mining to 100")
    view = require_term_agree(net, "epoch 10", plain)
    if view["has_seal"] or view["removed"] or any(r["source"] != 0 for r in view["cities"].values()):
        raise Fail(f"epoch 10: {view}")
    out["epoch_10"] = require_model_entitlements(net, "epoch 10", None, boundary, plain)
    say(f"  epoch 10: no decision, {len(plain)} cities equal the genesis schedule on all {net.n} nodes")

    # ---- epoch 270: the refusals that need no seal. (c) a decision ONE base unit over the ceiling; a removal sealed before the window opens
    mine_to(net, miner, (boundary - 30) * EPOCH_LEN - 1, settle, "mining to epoch 270")
    refusals = out.setdefault("refused", {})
    d = tb_decide(over, boundary, 1, wdir / "over", unchecked=True)
    refusals["over_the_ceiling"] = tb_refuse_checked(net, miner, wdir / "over" / "seal.bin", plain, a, "(c) a decision one base unit over the ceiling")
    refusals["over_the_ceiling"]["total"] = d["total"]
    tb_decide(early, boundary, 1, wdir / "early")
    refusals["removal_before_the_window"] = tb_refuse_checked(net, miner, wdir / "early" / "seal.bin", plain, a, "(e) a removal sealed before the window opens")

    # ---- an award for a city that will stay (the control: it has activity and is never named); an award in flight for city 13
    mine_to(net, miner, (boundary - 28) * EPOCH_LEN + 1, settle, "mining to epoch 272")
    reg = (net_tip_h(net) + 1) // EPOCH_LEN
    aw = pay("award", "--city", str(TB_AWARD_CITY), "--total", str(10 * COIN), "--schedule", AWARD_SCHEDULE, "--expiry-epoch", str(reg + AWARD_EXPIRY_EPOCHS),
             "--out", str(wdir / "award-active.json"), "--node", grpc_of(net, miner))
    item_accepted(aw, "the control city's award")
    mine_item_block(net, miner, settle, "the block that registers the control city's award")

    # ---- (b)/(d) revision 1: a seal and its one chunk, offered to a node that does NOT mine, carried by a block mined at another
    mine_to(net, miner, seal_epoch_1 * EPOCH_LEN - 1, settle, f"mining to epoch {seal_epoch_1}")
    r1 = tb_decide(rev1, boundary, 1, wdir / "rev1")
    chunk_files_1 = [wdir / "rev1" / f"chunk-{i}.bin" for i in range(r1["chunks"])]
    blk = tb_item_block(net, miner, submitter, [wdir / "rev1" / "seal.bin"], settle, a.item_wait, "revision 1's seal")
    v = require_term_agree(net, "after revision 1's seal", [TB_LIFTED, TB_DOWN])
    if not (v["has_seal"] and v["seal"]["revision"] == 1 and v["seal"]["chunk_count"] == r1["chunks"] and v["seal"]["chunks_received"] == 0
            and v["seal"]["total"] == r1["total"] and [n["city"] for n in v["named_for_removal"]] == [TB_LIFTED]):
        raise Fail(f"after revision 1's seal the nodes read {v}")
    tb_item_block(net, miner, submitter, chunk_files_1, settle, a.item_wait, "revision 1's chunk")
    v = require_term_agree(net, "after revision 1's chunk", [TB_LIFTED])
    if not (v["seal"]["complete"] and v["seal"]["chunks_received"] == r1["chunks"]):
        raise Fail(f"revision 1 is not complete after its chunk: {v['seal']}")
    out["revision_1"] = {"seal_height": v["seal"]["seal_height"], "chunks": r1["chunks"], "named": v["named_for_removal"], "carried_in_block": blk["height"]}
    say(f"  revision 1 (seal + {r1['chunks']} chunk) relayed from node {submitter}, mined at node {miner}: complete, names city {TB_LIFTED}, identical on all {net.n} nodes")
    # the freeze: a named city registers no new award (from the seal), either refused at the lane or never carried by a block
    awards_before = require_awards_agree(awards_on_all(net), None, "before the freeze probe")
    fz = pay("award", "--city", str(TB_LIFTED), "--total", str(10 * COIN), "--schedule", AWARD_SCHEDULE,
             "--expiry-epoch", str((net_tip_h(net) + 1) // EPOCH_LEN + AWARD_EXPIRY_EPOCHS), "--out", str(wdir / "award-frozen.json"), "--node", grpc_of(net, miner))
    if fz.get("result") == "accepted":
        mine_item_block(net, miner, settle, "the block the frozen award was offered to")
    after = require_awards_agree(awards_on_all(net), None, "after the freeze probe")
    if after["live"] != awards_before["live"]:
        raise Fail(f"the named city {TB_LIFTED} registered an award after the seal: live {awards_before['live']} -> {after['live']}")
    out["freeze_probe"] = {"lane": fz.get("result"), "reason": fz.get("reason"), "live_awards_before": awards_before["live"], "live_awards_after": after["live"]}
    say(f"  the named city {TB_LIFTED} registers no award: {fz.get('result')} at the lane ({str(fz.get('reason'))[:100]!r}), the award table did not grow")

    # ---- an award in flight for city 13 (it will be named by revision 2 and must still be removable: expired = zero encumbrance)
    mine_to(net, miner, (boundary - 19) * EPOCH_LEN + 1, settle, "mining to epoch 281")
    reg = (net_tip_h(net) + 1) // EPOCH_LEN
    item_accepted(pay("award", "--city", str(TB_INFLIGHT), "--total", str(10 * COIN), "--schedule", AWARD_SCHEDULE, "--expiry-epoch", str(reg + 4),
                      "--out", str(wdir / "award-inflight.json"), "--node", grpc_of(net, miner)), "the in-flight award")
    mine_item_block(net, miner, settle, "the block that registers city 13's award")

    # ---- (d) revision 2 REPLACES revision 1 before the cutoff: a bigger decision in several chunks, two to a block; it un-names city 9
    mine_to(net, miner, seal_epoch_2 * EPOCH_LEN - 1, settle, f"mining to epoch {seal_epoch_2}")
    r2 = tb_decide(rev2, boundary, 2, wdir / "rev2")
    if r2["chunks"] < 3:
        raise Fail(f"revision 2 is {r2['chunks']} chunk(s): raise --tb-mass so it spans two blocks (at most {term_constants()['TERM_CHUNKS_PER_BLOCK']} chunks a block)")
    chunk_files_2 = [wdir / "rev2" / f"chunk-{i}.bin" for i in range(r2["chunks"])]
    tb_item_block(net, miner, submitter, [wdir / "rev2" / "seal.bin"], settle, a.item_wait, "revision 2's seal")
    v = require_term_agree(net, "after revision 2's seal", [TB_LIFTED, TB_DORMANT, TB_INFLIGHT])
    if not (v["seal"]["revision"] == 2 and v["seal"]["chunks_received"] == 0 and not v["seal"]["complete"] and v["seal"]["chunk_count"] == r2["chunks"]
            and sorted(n["city"] for n in v["named_for_removal"]) == [TB_DORMANT, TB_INFLIGHT]):
        raise Fail(f"after revision 2's seal the nodes read {v}")
    say(f"  revision 2's seal replaced revision 1 ({r2['chunks']} chunks, none landed): city {TB_LIFTED} is no longer named; the incomplete replacement stands, identical on all {net.n} nodes")
    progress = []
    per_block = term_constants()["TERM_CHUNKS_PER_BLOCK"]
    for n in range(0, len(chunk_files_2), per_block):
        batch = chunk_files_2[n:n + per_block]
        tb_item_block(net, miner, submitter, batch, settle, a.item_wait, f"revision 2's chunks {n}..{n + len(batch) - 1}")
        v = require_term_agree(net, f"after revision 2's chunks {n}..", [TB_DORMANT])
        progress.append(v["seal"]["chunks_received"])
    if progress != [min(per_block * (i + 1), r2["chunks"]) for i in range(len(progress))] or not v["seal"]["complete"]:
        raise Fail(f"revision 2's chunks landed as {progress}, the seal reads {v['seal']}")
    out["revision_2"] = {"chunks": r2["chunks"], "landed_per_block": progress, "total": r2["total"], "removals": r2["removals"], "seal_height": v["seal"]["seal_height"]}
    say(f"  revision 2's {r2['chunks']} chunks crossed the lane {per_block} a block (landed {progress}): complete, identical on all {net.n} nodes")
    # a replayed older seal is refused for ever; a seal after the cutoff is refused
    refusals["replayed_older_revision"] = tb_refuse_checked(net, miner, wdir / "rev1" / "seal.bin", [TB_LIFTED], a, "(d) revision 1 replayed after revision 2", expect_seal_revision=2)
    mine_to(net, miner, cutoff_h + 3, settle, f"mining past the cutoff (epoch {boundary - notice})")
    tb_decide(rev2, boundary, 3, wdir / "late")
    refusals["after_the_cutoff"] = tb_refuse_checked(net, miner, wdir / "late" / "seal.bin", [TB_LIFTED], a, "a seal after the cutoff", expect_seal_revision=2)

    # ---- (h) a node is killed and restarted mid-term, with the decision stored: its schedule must come back from disk
    ra = argparse.Namespace(**{**vars(a), "burst": a.tb_burst, "while_down": a.tb_while_down})
    r: dict = {}
    cmd_restart(ra, net, r)
    out["restart_mid_term"] = r
    tip = require_single_tip(net, "after the restart", timeout=settle)
    if tip["height"] >= boundary_h - 13:
        raise Fail(f"the restart leg left the network at {tip['height']}: no room for the partition before the boundary at {boundary_h}")
    v = require_term_agree(net, "after the restart", [TB_DORMANT, TB_INFLIGHT, TB_LIFTED, TB_DOWN])
    if not (v["seal"]["revision"] == 2 and v["seal"]["complete"]):
        raise Fail(f"after the restart the decision is not the complete revision 2: {v['seal']}")
    say(f"  node {a.node if a.node is not None else net.n - 1} restarted with revision 2 on disk: all {net.n} nodes read the same complete decision at height {tip['height']}")

    # ---- the last epoch before the boundary. (A spend naming the ADDED city is not built here: the wallet's `send` refuses an id past the genesis roster
    # (wallet/src/send.rs, ROSTER_SIZE), so a live test of the node's CityNotYetAdmitted refusal needs a wallet change that is not this story's.)
    mine_to(net, miner, boundary_h - 5, settle, "mining to the last epoch before the boundary")

    # ---- (g) a partition across the boundary: fork at height % 10 == 7, both halves cross it (A: 6 blocks, B: 11)
    mine_to(net, miner, boundary_h - 3, settle, "positioning the fork")
    fork = require_single_tip(net, "the fork point", timeout=settle)["height"]
    if fork % EPOCH_LEN != EPOCH_LEN - 3 or a.part_a < 4 or a.part_b <= a.part_a:
        raise Fail(f"fork {fork}: need height % {EPOCH_LEN} == {EPOCH_LEN - 3}, --part-a >= 4 and --part-b > --part-a")
    watch = [TB_DORMANT, TB_INFLIGHT, TB_LIFTED, TB_DOWN, TB_UP, TB_ADDED, mass_cities[0], TB_CONTROLS[0]]
    halves: dict[str, dict] = {}

    def look(net_, half_a, half_b, sa, sb, _r):
        va = require_term_agree(net_, "half A before the heal", watch, half_a)
        vb = require_term_agree(net_, "half B before the heal", watch, half_b)
        if sa["height"] == sb["height"]:
            raise Fail("the two halves stand at one height")
        if {**va, "tip_height": 0} != {**vb, "tip_height": 0}:
            raise Fail(f"the two halves applied the boundary differently: {va} vs {vb}")
        halves.update({"a": {"height": sa["height"], "removed": va["removed"]}, "b": {"height": sb["height"], "removed": vb["removed"]}})
        say(f"  before the heal: half A (height {sa['height']}) and half B ({sb['height']}) each crossed the boundary and hold the same term state: removed {va['removed']}")

    b = argparse.Namespace(**{**vars(a), "blocks_a": a.part_a, "blocks_b": a.part_b, "on_diverged": look})
    pr: dict = {}
    say(f"term-boundary partition: fork at {fork}, boundary {boundary_h} inside BOTH sides: A mines {a.part_a}, B mines {a.part_b}")
    cmd_partition_heal(b, net, pr)
    if not halves:
        raise Fail("the before-the-heal look never ran")
    out["partition_across_boundary"] = pr | {"fork_height": fork, "halves_before_heal": halves}
    tip = require_single_tip(net, "after the heal", timeout=settle)
    removed_expected = [[TB_DORMANT, boundary], [TB_INFLIGHT, boundary]]
    v = require_term_agree(net, "after the heal", watch)
    if v["removed"] != removed_expected or v["term"] != 1 or v["tip_height"] < boundary_h:
        raise Fail(f"after the heal the term state is {v}")
    say(f"  healed: one tip at {tip['height']}, one schedule: term 1, removed {v['removed']}, identical on all {net.n}")

    # ---- the term after the boundary: every figure is the model's, with the decision (and every control, the genesis schedule)
    checked = sorted(set(plain) | {TB_ADDED})
    out["after_boundary"] = []
    base = net_tip_h(net)
    for n, target in enumerate((base, base + 8, base + 8 + 4 * EPOCH_LEN)):
        if n:
            mine_to(net, miner, target, settle, f"mining to {target}")
        vv = require_term_agree(net, f"term 1 at {target}", [*watch, TB_AWARD_CITY])
        row = {c: vv["cities"][str(c)] for c in (TB_DORMANT, TB_INFLIGHT, TB_LIFTED, TB_DOWN, TB_UP, TB_ADDED)}
        if row[TB_DORMANT]["removed_epoch"] != boundary or not row[TB_DORMANT]["removed"] or row[TB_INFLIGHT]["removed_epoch"] != boundary or not row[TB_INFLIGHT]["removed"]:
            raise Fail(f"term 1 at {target}: the dormant city and the one with an award in flight must be removed at epoch {boundary}: {row}")
        if row[TB_LIFTED]["removed"] or row[TB_LIFTED]["named_for_removal"] or vv["cities"][str(TB_AWARD_CITY)]["removed"]:
            raise Fail(f"term 1 at {target}: city {TB_LIFTED} (named, then lifted) or city {TB_AWARD_CITY} (active) was removed: {row}")
        if row[TB_DOWN]["source"] != 1 or int(row[TB_DOWN]["annual_rate"]) != g0 * 8 // 10 or row[TB_UP]["source"] != 1 or row[TB_ADDED]["source"] != 1:
            raise Fail(f"term 1 at {target}: the decision's rates are not in force: {row}")
        ent = require_model_entitlements(net, f"term 1 at {target}", rev2, boundary, checked)
        out["after_boundary"].append({"height": target, "entitlement": ent, "removed": vv["removed"]})
        say(f"  height {target} (epoch {target // EPOCH_LEN}): the decision is in force; {len(checked)} cities' entitlement on all {net.n} nodes equals the model "
            f"(removed city 5 frozen, added city {TB_ADDED} accruing, the rest on the genesis schedule)")
        if n == 0:
            tip = require_single_tip(net, "the spends after the boundary", timeout=settle)
            out["spends_after"] = {"removed_city": tb_payment_refusal(net, wdir, wa, wb, TB_DORMANT, miner, tip, re.compile(r"\bCityRemoved\b"),
                                                                      f"(e) a spend naming removed city {TB_DORMANT}")}
    out["notes"] = ["entitlement is read back as available - demurrage_in + outflow on cities no award touches; cities 11 and 13 (awards) are checked by flags and rates only",
                    "a spend naming the added city is NOT exercised: the wallet's `send` refuses an id past the genesis roster (wallet/src/send.rs ROSTER_SIZE), so CityNotYetAdmitted and the added city as a destination are unit-tested, not live",
                    "(e) as built: D-211's chain gate is ENCUMBRANCE, and an award cannot be in force at the boundary for a named city (the freeze + the 6-epoch expiry window), so the SKIP of an encumbered removal is a unit-test path, not a live one"]


def net_tip_h(net: A.Net) -> int:
    return require_single_tip(net, "reading the tip", timeout=120)["height"]


def tb_refuse_checked(net: A.Net, miner: int, seal: Path, cities: list[int], a, what: str, expect_seal_revision: int | None = None) -> dict:
    """A seal the chain must not take: offered to EVERY node. Nodes that refuse it at the lane agree on the words; if any lane takes it, the block
    carrying it must not take it, and what the nodes read is unchanged either way (the same term state before and after)."""
    before = require_term_agree(net, f"before: {what}", cities)
    with cf.ThreadPoolExecutor(max_workers=net.n) as ex:
        rs = list(ex.map(lambda i: tb_offer(net, seal, i), range(net.n)))
    taken = [i for i, r in enumerate(rs) if r.get("result") == "accepted"]
    out: dict = {"refused_at_the_lane": net.n - len(taken), "taken_by_the_lane": taken, "reasons": sorted({str(r.get("reason")) for r in rs if r.get("result") == "rejected"})}
    bad = [r for r in rs if r.get("result") not in ("rejected", "accepted")]
    if bad:
        raise Fail(f"{what}: {bad[0]}")
    if taken:
        time.sleep(a.item_wait)
        rows = mine(net, miner, 1)
        if len(rows) != 1:
            raise Fail(f"{what}: the block meant to refuse it was not mined")
        require_single_tip(net, f"{what}: after the block", timeout=a.settle, want=rows[0]["hash"])
        out["block_after"] = rows[0]["height"]
    after = require_term_agree(net, f"after: {what}", cities, ignore_height=bool(taken))
    cmp_before, cmp_after = ({k: v for k, v in x.items() if k not in ("tip_height", "tip_epoch")} for x in (before, after))
    if cmp_before != cmp_after:
        raise Fail(f"{what}: the term state changed: {cmp_before} -> {cmp_after}")
    if expect_seal_revision is not None and (not after["has_seal"] or after["seal"]["revision"] != expect_seal_revision):
        raise Fail(f"{what}: the standing seal is not revision {expect_seal_revision}: {after['seal']}")
    if not taken and len(out["reasons"]) != 1:
        raise Fail(f"{what}: the nodes refused it in different words: {out['reasons']}")
    say(f"  {what}: refused by {out['refused_at_the_lane']} lane(s); {'a lane took it and the chain did not carry it; ' if taken else ''}the term state is unchanged on all {net.n} nodes ({(out['reasons'] or ['-'])[0][:110]!r})")
    return out



# --------------------------------------------------------------------------------------------------------------
# Story 4.8 T5 L4: a Poisson block process on the AGC miner (the retired Tari proxy path of `agcnet.py orphan-baseline` is gone)
# --------------------------------------------------------------------------------------------------------------
def parse_miner_list(text: str) -> list[int]:
    try:
        ms = [int(x) for x in text.split(",") if x.strip() != ""]
    except ValueError as e:
        raise Fail(f"--miners wants node numbers separated by commas, got {text!r}") from e
    if not ms or len(set(ms)) != len(ms) or any(m < 0 for m in ms):
        raise Fail(f"--miners wants one or more distinct node numbers, got {text!r}")
    return ms


def rate_interval_to_w(rate: float, interval: float, T: float) -> float | None:
    """w = -T ln(1 - rate), the conflict window; None when the rate is 0 or 1 (only bounded, never zero or infinite)."""
    return (-T * math.log(1 - rate)) if 0 < rate < 1 else None


def w_with_interval(k: int, n: int, T: float) -> dict:
    """The stale rate k/n with its Wilson 95% interval, and w = -T ln(1 - rate) at the point and at each end of that interval (w grows with the rate).
    An end at rate 0 is w 0.0 (exactly: no conflict); an end at rate 1 is None (unbounded)."""
    lo, hi = A.wilson(k, n)
    def w_end(r: float) -> float | None:
        if r <= 0:
            return 0.0
        return (-T * math.log(1 - r)) if r < 1 else None
    rate = (k / n) if n else None
    return {"stale": k, "blocks": n, "rate": rate, "rate_wilson95": [lo, hi],
            "T_s": T, "w_s": rate_interval_to_w(rate, T, T) if n else None, "w_wilson95_s": [w_end(lo), w_end(hi)]}


def count_stale(records: list[dict], canon: dict[int, str]) -> dict:
    """A block a node accepted is canonical iff the final chain holds its hash at its height; otherwise it is an orphan (stale). A submission the
    node REFUSED (its tip had moved under the template: `cannot follow the tip`, or any other error) is not a block and is counted apart: it is
    the node refusing to extend a tip it no longer has, which a real miner would avoid by refreshing its template."""
    accepted = [r for r in records if r.get("hash")]
    stale = [r for r in accepted if canon.get(r["height"]) != r["hash"]]
    return {"submitted": len(records), "accepted": len(accepted), "refused": len(records) - len(accepted),
            "stale": len(stale), "canonical": len(accepted) - len(stale), "stale_hashes": [r["hash"] for r in stale]}


def mine_one_block(net: A.Net, node: int) -> dict:
    """One `agc_miner --blocks 1` against `node`, no retry: the row it printed, or {"error": ...}."""
    if not MINER.exists():
        raise Fail(f"{MINER} is missing: build it (cd node && cargo build --release -p agc_node --bins)")
    cmd = [str(MINER), "--fail-fast", "--grpc", f"http://127.0.0.1:{net.nodes[node]['grpc']}", "--network", "localnet", "--miner-index", str(node % 250),
           "--blocks", "1", "--monerod", net.monerod, "--xmr-addr", net.xmr_addr]
    try:
        r = subprocess.run(cmd, capture_output=True, text=True, timeout=120)
    except subprocess.TimeoutExpired:
        return {"error": "agc_miner timed out after 120 s"}
    rows = [json.loads(line) for line in r.stdout.splitlines() if line.startswith("{")]
    if r.returncode != 0 or not rows:
        return {"error": r.stderr.strip()[-300:] or f"exit {r.returncode}"}
    return rows[0]


def latest_clock_offset() -> str | None:
    files = sorted((A.RUN / "results").glob("clock-offset-*.json"))
    return files[-1].name if files else None


def cmd_poisson_mine(a: argparse.Namespace, net: A.Net) -> int:
    import random
    miners = parse_miner_list(a.miners)
    for m in miners:
        if m >= net.n:
            raise Fail(f"--miners names node {m}, the network has {net.n}")
    if a.blocks < 1 or a.interval <= 0:
        raise Fail("poisson-mine needs --blocks >= 1 and --interval > 0")
    nodes = list(range(net.n))
    t_wall0, t_mono0 = time.time(), time.monotonic()
    tip_log: dict[int, list[dict]] = {i: [] for i in nodes}     # every change of a node's tip: first poll that saw it
    stop_poll = threading.Event()

    def poller(i: int) -> None:
        last = None
        while not stop_poll.is_set():
            t0 = time.time()
            try:
                t = agc_tip(net, i)
            except Fail as e:
                tip_log[i].append({"error": str(e)[:200], "t": t0})
                return
            t1 = time.time()
            if t and t["hash"] != last:
                last = t["hash"]
                tip_log[i].append({"hash": t["hash"], "height": t["height"], "t_poll": t0, "t_reply": t1, "t_mid": (t0 + t1) / 2})
            time.sleep(max(0.0, 0.1 - (t1 - t0)))
    pollers = [threading.Thread(target=poller, args=(i,), daemon=True) for i in nodes]
    for th in pollers:
        th.start()
    time.sleep(0.5)
    rng0 = random.Random(a.seed)
    lock = threading.Lock()
    claimed = [0]
    records: list[dict] = []
    errors: list[str] = []
    mean = a.interval * len(miners)
    deadline = time.monotonic() + 5 * a.blocks * a.interval + 120

    def worker(node: int, rng: random.Random) -> None:
        nxt = time.monotonic() + rng.expovariate(1.0 / mean)
        while time.monotonic() < deadline:
            now = time.monotonic()
            if now < nxt:
                time.sleep(min(0.03, nxt - now))
                continue
            with lock:
                if claimed[0] >= a.blocks:
                    return
                claimed[0] += 1
            t_sub = time.time()
            row = mine_one_block(net, node)
            t_done = time.time()
            rec = {"miner": node, "t_submit": t_sub, "t_done": t_done}
            if "error" in row:
                rec.update({"hash": None, "error": row["error"]})
                errors.append(f"miner {node}: {row['error']}")
            else:
                rec.update({"hash": row["hash"], "height": row["height"], "bytes": row.get("block_bytes"), "payments": row.get("payments", 0) + row.get("two_input_payments", 0)})
            with lock:
                records.append(rec)
            nxt += rng.expovariate(1.0 / mean)     # arrivals are scheduled: a slow miner does not slow the process
    threads = [threading.Thread(target=worker, args=(m, random.Random(rng0.getrandbits(64)))) for m in miners]
    for th in threads:
        th.start()
    for th in threads:
        th.join()
    say(f"poisson-mine: {claimed[0]} blocks claimed, settling")
    # settle: every node on one tip, stable for 3 s (at most 120 s)
    end = time.monotonic() + 120
    settled = False
    while time.monotonic() < end:
        tips = {i: (tip_log[i][-1].get("hash") if tip_log[i] else None) for i in nodes}
        if len(set(tips.values())) == 1 and None not in tips.values():
            time.sleep(3)
            if len({tip_log[i][-1].get("hash") for i in nodes}) == 1:
                settled = True
                break
        time.sleep(0.5)
    stop_poll.set()
    for th in pollers:
        th.join(timeout=5)
    final = agc_tip(net, 0)
    canon: dict[int, str] = {}
    heights = sorted({r["height"] for r in records if r.get("hash")})
    for h in heights:
        canon[h] = hash_at(net, 0, h)
    acct = count_stale(records, canon)
    records.sort(key=lambda r: r["t_submit"])
    for r in records:
        r["tip_time_per_node"] = {}
        if r.get("hash"):
            for i in nodes:
                hit = next((e for e in tip_log[i] if e.get("hash") == r["hash"]), None)
                r["tip_time_per_node"][str(i)] = None if hit is None else {"t_mid": hit["t_mid"], "t_reply": hit["t_reply"], "after_submit_s": hit["t_mid"] - r["t_submit"]}
            r["canonical"] = canon.get(r["height"]) == r["hash"]
    problems = list(errors)
    if not settled:
        problems.append("the nodes did not settle on one tip within 120 s of the last block")
    res = {"command": "poisson-mine", "started": time.strftime("%FT%T", time.localtime(t_wall0)), "args": {"blocks": a.blocks, "interval_s": a.interval, "miners": miners, "seed": a.seed},
           "build": {"repo_head": subprocess.run(["git", "-C", str(A.ROOT), "rev-parse", "HEAD"], capture_output=True, text=True).stdout.strip(),
                     "agc_miner": str(MINER)},
           "hosts": {str(i): net.host_of(i) for i in nodes} if hasattr(net, "host_of") else {},
           "clock_offset_file": latest_clock_offset(),
           "clock_note": "tip times come from this host's own polls of each node's /get_agc_tip (every 100 ms; t_mid is the midpoint of poll and reply, so the error on a "
                         "remote node is up to half the tunnel round trip, the 100 ms poll period, and no ssh clock offset applies). The offset file names the offset "
                         "to apply to any node-side log timestamp compared with these.",
           "model_note": "agc_miner builds its template and submits in one run (no hold flag): each Poisson arrival runs it afresh against its node's tip, so a miner's template is never "
                         "older than the miner's own run (~its template+submit time). Orphans therefore come from propagation (a rival's block not yet at this node), not from a held "
                         "template; a submit whose node tip moved under the template is REFUSED, counted apart as `refused`, never as a block.",
           "settled": settled, "final_tip": final, "accounting": acct,
           "stale_rate": w_with_interval(acct["stale"], acct["accepted"], a.interval),
           "problems": problems, "blocks": records}
    out = Path(a.out)
    out.parent.mkdir(parents=True, exist_ok=True)
    out.write_text(json.dumps(res, indent=1))
    sr = res["stale_rate"]
    say(f"poisson-mine: {acct['accepted']} accepted, {acct['refused']} refused, {acct['stale']} stale; rate {sr['rate']} {sr['rate_wilson95']}, w {sr['w_s']} s; result {out}")
    return 1 if (problems and not settled) else 0


def main() -> int:
    MINE_RETRIES.clear()  # review patch: a fresh list per invocation
    MINED.clear(), RUN_LIVENESS.clear(), LEG_INPUT.clear()      # Story 16.31
    ap = argparse.ArgumentParser(description=__doc__, formatter_class=argparse.RawDescriptionHelpFormatter)
    sub = ap.add_subparsers(dest="cmd", required=True)
    for name in ("propagate", "partition-heal", "restart", "foundation-signer", "payment", "mechanism4", "mechanism3", "relay", "mvp", "young-city-cap", "prune", "term-boundary", "authority-sign", "authority-hybrid", "sync-pieces", "relay-compact", "checkpoint-door", "eclipse", "hostile-peer", "pair-restore", "list-activation", "wallet-live", "pow-legs", "all"):
        p = sub.add_parser(name)
        p.add_argument("--scale", choices=("default", "production"), default="default", help="Story 16.32: production = every city counter on every node, the rewind depth, the width preset and a slow node (RandomX without JIT, a CPU limit); needs `up.sh --slow-node N` with AGC_LOCALNET_WIDTH_PRESET=1; legs: " + ", ".join(PRODUCTION_LEGS))
        p.add_argument("--skip-foundation-signer", action="store_true", help="foundation-signer: skip the refusal leg (a binary built without the feature has nothing to refuse)")
        p.add_argument("--miner", type=int, default=0)
        p.add_argument("--sequential", type=int, default=10)
        p.add_argument("--concurrent", type=int, default=8)
        p.add_argument("--timeout", type=float, default=30.0, help="seconds for one block to reach every node")
        p.add_argument("--settle", type=float, default=120.0)
        p.add_argument("--blocks-a", type=int, default=20, help="blocks the losing half mines = the depth of the reorg on its nodes")
        p.add_argument("--blocks-b", type=int, default=25)
        p.add_argument("--dial-after", type=float, default=100.0)
        p.add_argument("--heal-timeout", type=float, default=300.0)
        p.add_argument("--node", type=int, default=None, help="restart: the victim (default the last node)")
        p.add_argument("--burst", type=int, default=60, help="restart: blocks the miner tries to push into the victim")
        p.add_argument("--kill-after", type=float, default=1.0, help="restart: seconds into the burst the kill lands")
        p.add_argument("--while-down", type=int, default=40)
        p.add_argument("--failpoint", default="after_engine_commit:3", help="restart: the AGC_FAILPOINT the victim is started with (Story 2.10; '' skips the run; needs a --features failpoints build)")
        p.add_argument("--rejoin-timeout", type=float, default=180.0)
        p.add_argument("--fund", type=int, default=2, help="payment: coinbase blocks that pay the sending wallet")
        p.add_argument("--last-epoch", type=int, default=WRAP_EPOCH + 2, help=f"mechanism4: the last epoch of the walk (the lap wraps at {WRAP_EPOCH})")
        p.add_argument("--legs", default="walk,partition,restart", help="mechanism4: any of walk, partition, restart")
        p.add_argument("--part-a", type=int, default=6, help="mechanism4: blocks the losing half mines past a fork at height%%10==7 (crosses the boundary)")
        p.add_argument("--part-b", type=int, default=11, help="mechanism4: blocks the winning half mines")
        p.add_argument("--lap-nodes", type=int, default=2, help="mechanism4: nodes whose ALL 28,414 counters are read at the lap wrap (1..n: the first and last, then the rest in order)")
        p.add_argument("--m3-part-a", type=int, default=3, help="mechanism3: blocks the losing half mines (keep the whole run inside the awards' expiry)")
        p.add_argument("--m3-part-b", type=int, default=5, help="mechanism3: blocks the winning half mines (it carries release 3)")
        p.add_argument("--m3-burst", type=int, default=30, help="mechanism3: blocks the miner tries to push into the restart's victim")
        p.add_argument("--m3-while-down", type=int, default=10, help="mechanism3: blocks mined while the victim is down")
        p.add_argument("--relay-wait", type=float, default=30.0, help="relay: seconds for a payment offered to one node to be pending on every node")
        p.add_argument("--item-wait", type=float, default=5.0, help="relay: seconds to let an award offered to one node reach the miner's lane before mining")
        p.add_argument("--quick", action="store_true", help="mvp: the development smoke run: no partition, no year boundary, the first and last node's counters read; works on any network, one node is enough")
        p.add_argument("--target", type=int, default=None, help=f"prune: the tip to mine to (default {RETENTION + 100}; the floor is the tip minus {REWIND} once the tip is {RETENTION})")
        p.add_argument("--only-fresh", action="store_true", help="prune: only the last step (wipe a pruned node and let it sync), on a network a full run left past the floor")
        p.add_argument("--seed-node", type=int, default=None, help="prune: the pruned node the wiped node is seeded from (default: the first pruned node that is not the victim)")
        p.add_argument("--sync-timeout", type=float, default=900.0, help="prune, sync-pieces: seconds for the wiped node (prune) or the restarted victim (sync-pieces) to reach the tip")
        p.add_argument("--tb-legs", default="decided", help="term-boundary: undecided (scenario a) or decided (scenarios b-h); each from a CLEAN genesis")
        p.add_argument("--tb-mass", type=int, default=700, help="term-boundary: cities each re-rated by revision 2, so the decision spans several chunks (3 or more)")
        p.add_argument("--tb-burst", type=int, default=40, help="term-boundary: blocks the miner tries to push into the restart's victim (the run must stay before the boundary)")
        p.add_argument("--tb-while-down", type=int, default=20, help="term-boundary: blocks mined while the victim is down")
        p.add_argument("--sp-leg", default="pieces", help="sync-pieces: pieces (the victim takes a block above one message through t/agcsync/2) or v1-only (its peers offer no version 2)")
        p.add_argument("--sp-after", type=int, default=3, help="sync-pieces: blocks mined after the block carrying the payment")
        p.add_argument("--rc-payments", type=int, default=3, help="relay-compact: real payments mined into the one block (at least 3: wallet 0's is also proved a second time, the variant)")
        p.add_argument("--rc-fetch-control", action="store_true", help="relay-compact (Story 22.17): the cold node is down while the block is mined, so it takes it by the poll and the fetch (method 6); the leg fails if the cold node did not take it by the poll, no served fetch asked for an id, or an asked id is not in the named block")
        p.add_argument("--rc-fetch-control-wait", type=float, default=5.0, help="relay-compact: seconds the cold node stays down after the block (--rc-fetch-control)")
        p.add_argument("--past-cap", action="store_true", help="partition-heal (Story 16.17): the losing half mines MAX_REWIND_DEPTH + ROOT_WINDOW_LEN // 2 blocks (read from the source), is expected to stay stuck after the heal (measured: it stays healthy at constant difficulty, 5.12); the repair command is tried and, if refused, the resync from scratch is timed per node")
        p.add_argument("--script", default="all", help="hostile-peer (Story 18.11): session-fill (H1, EA-3), stream-pin (H2, DW-947), or all (the default, what the night tier runs)")
        p.add_argument("--samples", type=int, default=20, help="hostile-peer: honest get_agc_tip calls timed by each tool run")
        p.add_argument("--victim", type=int, default=None, help="hostile-peer: the node under attack (default the last node)")
        p.add_argument("--hostile-chain-blocks", dest="blocks", type=int, default=120, help="hostile-peer: blocks mined first, so the stream script has headers to stream")
        p.add_argument("--tool-timeout", type=float, default=300.0, help="hostile-peer: seconds one agc_hostile_peer run may take")
        p.add_argument("--stuck-timeout", type=float, default=180.0, help="past-cap, eclipse: seconds to wait for a node to report itself stuck after the heal (it may never, at constant difficulty)")
        p.add_argument("--resync-node", type=int, default=None, help="past-cap: also time RESYNC_FROM_SCRATCH on this (healthy) node after the recovery")
        p.add_argument("--x-blocks", type=int, default=3, help="checkpoint-door: blocks X's half mines (below the work-parity share of --y-blocks by default)")
        p.add_argument("--y-blocks", type=int, default=8, help="checkpoint-door: blocks Y's half mines")
        p.add_argument("--settle-honoured", type=float, default=60.0, help="checkpoint-door: seconds to watch the A nodes stay on X when X is at or above the work-parity share")
        p.add_argument("--legs-eclipse", dest="legs", default="a1", help="eclipse: ONE of a1 (3 hostile frozen), a2 (all frozen), a3 (a1 with force_sync_peers), a4 (a1 with pinned_peers, Story 20.16), b (DW-632's case, from genesis)")
        p.add_argument("--hostile-blocks", type=int, default=30, help="eclipse: blocks the hostile branch has when the victim meets the honest peer")
        p.add_argument("--honest-blocks", type=int, default=45, help="eclipse: blocks the honest (heavier) branch has")
        p.add_argument("--b-margin", type=int, default=60, help="eclipse b: blocks the hostile branch is mined past MAX_REWIND_DEPTH")
        p.add_argument("--pair-confirm-depth", type=int, default=10, help="pair-restore (Story 24.7b): blocks the wallet waits before it makes a repeat payment (wallet::pair_state::CONFIRM_DEPTH)")
        p.add_argument("--depth", type=int, default=2, help="payment: blocks below the tip at which `confirm` forgets a payment (the shipped wallet uses 720)")
        p.add_argument("--pow-legs", default="A,B,C,D,E", help="pow-legs (Story 19.17b): the legs to run, by letter (case-insensitive; an unknown letter is refused); E needs a fresh network (it replaces block 1 first)")
        p.add_argument("--pow-threads", type=int, default=0, help="pow-legs: solver threads per miner (default: half the logical CPUs)")
        p.add_argument("--pow-hashrate", type=float, default=0.0, help="pow-legs: the miner's measured hashrate (H/s), for the miner's time limits (default: pow_legs.py's stated rate)")
    pm = sub.add_parser("poisson-mine", help="Story 4.8 L4: a Poisson block process on agc_miner across several nodes; stale rate, w, per-node tip times")
    pm.add_argument("--blocks", type=int, required=True)
    pm.add_argument("--interval", type=float, required=True, help="mean seconds between blocks for the whole network")
    pm.add_argument("--miners", required=True, help="node numbers, e.g. 0,3,5,8")
    pm.add_argument("--seed", type=int, default=None)
    pm.add_argument("--out", required=True)
    a = ap.parse_args()
    net = A.Net()
    if a.cmd == "poisson-mine":
        try:
            return cmd_poisson_mine(a, net)
        except Fail as e:
            print(f"FAIL: {e}", file=sys.stderr)
            return 1
    if net.cfg.get("proxies", True):
        say("note: this network was started with proxies; they play no part in an AGC run (up.sh --no-proxy skips them)")
    res: dict = {"nodes": net.n, "command": a.cmd, "started": time.strftime("%FT%T"), "scale": "default"}
    if a.target is None:
        a.target = RETENTION + 100      # prune's default; --scale production raises it to what it derives from the node
    try:
        if a.scale == "production":
            apply_production(a, net, res)
        if a.cmd in ("propagate", "all"):
            cmd_propagate(a, net, res.setdefault("propagate", {}))
        if a.cmd in ("partition-heal", "all"):
            cmd_partition_heal(a, net, res.setdefault("partition_heal", {}))
        if a.cmd in ("restart", "all"):
            cmd_restart(a, net, res.setdefault("restart_test", {}))
            cmd_restart_failpoint(a, net, res.setdefault("restart_failpoint", {}))
        if a.cmd in ("foundation-signer", "all"):
            cmd_foundation_signer(a, net, res.setdefault("foundation_signer", {}))
        if a.cmd == "payment":
            cmd_payment(a, net, res.setdefault("payment", {}))
        if a.cmd == "pair-restore":
            cmd_pair_restore(a, net, res.setdefault("pair_restore", {}))
        if a.cmd == "mechanism4":
            cmd_mechanism4(a, net, res.setdefault("mechanism4", {}))
        if a.cmd == "mechanism3":
            cmd_mechanism3(a, net, res.setdefault("mechanism3", {}))
        if a.cmd == "relay":
            cmd_relay(a, net, res.setdefault("relay", {}))
        if a.cmd == "mvp":
            cmd_mvp(a, net, res.setdefault("mvp", {}))
        if a.cmd == "young-city-cap":
            cmd_young_city_cap(a, net, res.setdefault("young_city_cap", {}))
        if a.cmd == "prune":
            cmd_prune(a, net, res.setdefault("prune", {}))
        if a.cmd == "term-boundary":
            cmd_term_boundary(a, net, res.setdefault("term_boundary", {}))
        if a.cmd == "authority-sign":
            cmd_authority_sign(a, net, res.setdefault("authority_sign", {}))
        if a.cmd == "authority-hybrid":
            cmd_authority_hybrid(a, net, res.setdefault("authority_hybrid", {}))
        if a.cmd == "sync-pieces":
            cmd_sync_pieces(a, net, res.setdefault("sync_pieces", {}))
        if a.cmd == "relay-compact":
            cmd_relay_compact(a, net, res.setdefault("relay_compact", {}))
        if a.cmd == "list-activation":
            cmd_list_activation(a, net, res.setdefault("list_activation", {}))
        if a.cmd == "wallet-live":
            cmd_wallet_live(a, net, res.setdefault("wallet_live", {}))
        if a.cmd == "pow-legs":
            cmd_pow_legs(a, net, res.setdefault("pow_legs", {}))
        if a.cmd == "checkpoint-door":
            import agc_attack
            ends_on_liveness("checkpoint-door")(agc_attack.cmd_checkpoint_door)(a, net, res.setdefault("checkpoint_door", {}))
        if a.cmd == "hostile-peer":
            import agc_attack
            ends_on_liveness("hostile-peer")(agc_attack.cmd_hostile_peer)(a, net, res.setdefault("hostile_peer", {}))
        if a.cmd == "eclipse":
            import agc_attack
            ends_on_liveness("eclipse")(agc_attack.cmd_eclipse)(a, net, res.setdefault("eclipse", {}))
    except Fail as e:
        res["verdict"] = f"FAIL: {e}"
        res["liveness"] = RUN_LIVENESS
        res["mine_retries"] = len(MINE_RETRIES)
        res["mine_retry_log"] = MINE_RETRIES
        p = A.save(net, RESULT_NAME.get(a.cmd, "agc_live_2_6h"), res)
        print(f"\nFAIL: {e}\nresult: {p}", file=sys.stderr)
        return 1
    res["verdict"] = "PASS"
    res["liveness"] = RUN_LIVENESS
    res["liveness_verdict"] = "fail" if any(b["verdict"] == "fail" for b in RUN_LIVENESS.values()) else (
        "incomplete" if any(b["verdict"] == "incomplete" for b in RUN_LIVENESS.values()) else "pass")      # `incomplete`: a check was not available, and is not a pass
    res["liveness_scope"] = LV.SCOPE
    res["mine_retries"] = len(MINE_RETRIES)
    res["mine_retry_log"] = MINE_RETRIES
    p = A.save(net, RESULT_NAME.get(a.cmd, "agc_live_2_6h"), res)
    say(f"PASS ({a.cmd}, {net.n} nodes). Result: {p}")
    return 0


if __name__ == "__main__":
    sys.exit(main())
