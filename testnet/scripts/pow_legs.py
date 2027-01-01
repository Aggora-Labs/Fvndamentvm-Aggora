#!/usr/bin/env python3
"""Story 19.17b (D-834, D-857 (d), D-914; AGC-07, AGC-08; DW-97, DW-1912, DW-1916 (viii)): TEN NODES RUN THE DIFFICULTY LEGS WITH REAL HASHING. The driver, its five
legs and their pure judges, on Story 19.13b's free-difficulty LocalNet profile, with Story 19.11's solver and Story 19.17a's tools (`agc_miner --stamp`, `--probe`,
`agc_pow_forge`, `up.sh` armed by AGC_LOCALNET_FREE_DIFFICULTY=1). WRITTEN and plan-checked by the dev session; THE RUN IS THE ORCHESTRATOR'S (OWED, on the server).

  python3 testnet/scripts/pow_legs.py --plan              starts NOTHING (no process, no port, no write): the processes, ports, memory, the stated hashrate, every
                                                          leg's arithmetic (blocks, hashes, minutes, stamp room), the block at which leg E's cap is expected to bind,
                                                          and the one command
  python3 testnet/scripts/pow_legs.py --plan --json       the same as one JSON document
  python3 testnet/scripts/pow_legs.py                     THE RUN, once: down.sh; the forge and agc_pay built FIRST (before ten nodes take the memory) with exactly
                                                          the nodes' features (`localnet-free-difficulty` and the `localnet-foundation-signer` that `up.sh --build`
                                                          adds to every node, so the forge's library is the nodes' library); up.sh --build (the profile armed); the
                                                          miner's hashrate measured; the plan re-checked against the budget; `agc_live.py pow-legs`; down.sh; the
                                                          result goes to testnet/results/story-19-17/pow_legs.json (written even when a step fails: `invalid`, why)
  python3 testnet/scripts/pow_legs.py --allow-long        the run, even when the plan's estimate is over the budget (6 h)
  python3 testnet/scripts/pow_legs.py --legs A,B          a subset by letter (case-insensitive; an unknown letter is refused before anything starts)

THE STAMP SCHEDULE (the one idea the legs rest on). The LWMA reads the stamps, not the clock. A stamp must exceed the median of the last 11 parents, be at most the
clock plus the future-time limit, and (AIP-0001) be at most that same limit BELOW the highest of those parents. So a miner can stamp a chain from LocalNet's genesis on
(18 Sep 2026) at a spacing of S seconds a block with the clock far ahead: S = 60 holds the target, a smaller S raises it (by at most Story 19.3's cap a block), a
larger S lowers it. A block costs about its target in RandomX hashes whatever it is stamped. What AIP-0001 changed for the legs, two things:
 - ONE block stamped at the clock (`template`, `limit`, the forge's honest control) ends the back-dating for good: no later block may be stamped more than the limit
   below it. So NO block is stamped at the clock before E-stamps, and leg A, whose honest control is, runs last of all. Leg B now does the first warm-up.
 - `median-plus-one` is refused where the last 11 stamps lie too far apart: at 120 s a block the median is 600 s below the highest, at 60 s it is 300 s. So a leg that
   stamps `median-plus-one` first mines one window at spacing:60 where the stamps before it need that (`level_out`).

THE CAP'S TWO REGIMES (Story 19.3: the next target is at most max(floor(p * permille / 1000), p + 1)). Below the target where floor(p * 1.010) exceeds p + 1 (200 at
1,010 permille) the bound is p + 1, which a natural LWMA step can also reach; there a step AT the bound is no evidence that the multiplicative cap bound. The judges
count the two apart (`cap_bound_counts`: `mult` and `floor`); evidence for DW-1912 is the `mult` count, above zero.

THE LEGS (stated BEFORE any run; every verdict is a pure judge's below, over the nodes' own answers, never this prose):
 A  LAST: six invalid blocks and the stamp pair (DW-97), at the target the legs before it leave (4 or more; run alone, it does leg B's warm-up itself):
    `agc_pow_forge --kind K` against all ten gRPC addresses for bad-pow, below-target, wrong-tag, forged-merkle-path, other-chain-id, replayed-monero-work,
    stamp-at-median, stamp-over-limit. Green: ten refusals, each with a non-empty reason, no node accepted, the tip unchanged on all ten. Control: `--kind honest` to
    node 0 is accepted and the ten reach one tip.
 B  first a warm-up, batches of 40 blocks at spacing:30 until the target is 4 or more; then a withheld branch: for k in 0 (the control), 1, 2, 3, 6: node 0 is cut from the nine, mines k blocks at spacing:60, the nine mine one; the bans are lifted. The
    winner is predicted from the targets the nodes named for each block (the node's chain work is the sum of `ChainRecord.target_difficulty`,
    `chain_storage/agc_state/mod.rs`); equal work keeps each node on what it saw first (k = 1: both block 1s share their parent's target), then one honest block decides.
    The loser's switch must be in its own log as a reorg from the fork height (depth 1 for the nine, k for node 0); the control (k = 0) records none.
 C  a split deeper than the cap, above difficulty 1: a warm-up into a stated band first; `past_cap_depths(MAX_REWIND_DEPTH, ROOT_WINDOW_LEN)` read from the node; half A held in a band around the fork's
    target, half B in a band at least 4 times higher (spacing 30 below the band, 60 in it, 120 above, re-read every 20 blocks), so B's first MAX_BRANCH_LEN blocks
    outweigh A's own. Then `agc_attack.past_cap_recovery`. Green: the five losers report `stuck:` (Story 18.13), each is repaired to the tip, the winners never moved.
    THE EXPECTED FINDING, stated before the run: at target 1 no loser reported stuck (docs/operations/private-testnet.md 5.12); above 1 with a heavier winner prefix the
    Story 18.13 report should fire. If it does not, that is the finding (filed with an owner), and the bands are NOT retuned until it does.
 C and E-reorg record every node stop they make, and liveness L4/L6 excuse a `sync.no_work_box` naming that node from the stop to 2 s after its new process starts.
 D  stamps at the median plus one and at the limit: a block at `median-plus-one` and one at `limit` (5 s margin) are each accepted by all ten; beside them the forge's
    `stamp-at-median` and `stamp-over-limit` are refused by all ten. Every node is probed: its median, limit and template stamp are recorded, and its clock offset to
    the driver as far as the probe shows it (the template stamp is the node's clock when the median is back-dated). After E, before A.
 E  the rise-cap leg of D-857 (d) (needs Story 19.3's cap; read from `genesis/MANIFEST.localnet.inputs` at run time, never from this file; without it every part of E
    is recorded `not run`, named, and legs A to D still run):
    (ii-g) FIRST, on the fresh chain: the halves mine different block 1s from the genesis (B heavier); a CONTROL node stopped before the split, wiped and header-synced
           from genesis (force_sync_peers naming winners, then restarted with its own arguments) gives the same next-height answer as the ten; (iii) a SIGKILL restart
           of a loser gives it too; the losers' logs record the reorg from the fork height.
    (ii)   reorgs of depth 30 and MAX_REWIND_DEPTH - 20 (read), after a warm-up to a stated band: the loser at spacing:60, the winner longer and held in leg C's higher
           band; the same control, restart and reorg record after each.
    (iv)   a majority of six nodes stamping `median-plus-one` (four honest at spacing:60, six of every ten blocks the majority's) for a stay of 100 and of 700 blocks
           from a stated warm-up band, each then back to spacing:60; `rise_cap_verdict` over the series the nodes named, block by block. The 700 stay must show
           `cap_bound_counts(...)["mult"]` above zero, or it is not evidence for DW-1912; the 100 stay from a small target sits in the +1 floor regime and is
           recorded as such. Then an explicit WARM-DOWN to leg E (i)'s band, and the HONEST CONTROL there (all ten at spacing:60, no stay, in the multiplicative
           regime): no step over the cap and no step at the multiplicative bound.
    (i)    from that band, two halves mine 60 blocks each from one fork, A at `median-plus-one` (block by block, its series read), B at `limit`; healed; one target per
           height at every sampled tip and after the heal; half A's series must cross the multiplicative cap (`mult` above zero), or (i) is not evidence for DW-1912.
    What it does NOT close: DW-1912 stays open, bounded by the length of a stay (D-857 (b)); the leg shows the cap holds on real nodes, not that a stay is harmless.
 THE SAMPLER: after each batch, a single tip on the nodes concerned, then `agc_miner --probe` against each; the series (height, node, target, stamp, tip) is kept in
 the result. "One hash target per height" (G4: no node answer gives a past height's target) is read as: at every sampled tip and after each reorg and restart, the
 nodes' answers for the next height are one number, equal to a control's that header-synced the final chain from genesis. EVERY sample a leg takes is folded into
 that leg's verdict (`fold_samples`): one differing answer makes the leg red; the final sample after the last leg is a part of the run's verdict.
 One leg's failure is that leg's `invalid` (its partial record kept, its bans lifted and its control node restarted); the run goes on unless the network no longer
 reaches one tip, and then the legs left are `not run`.
 Every leg ends on the six liveness checks (`@ends_on_liveness("pow-legs")`).

THE OWED RUNS OF 2026-12-11 (testnet/results/story-19-17/runs-2026-12-11/) sent the harness back (F1 to F5); what it does since:
 F1 each leg's verdict line carries its first reasons, and the record so far is written (atomically) to testnet/results/story-19-17/pow_legs.progress.json before
    and after EVERY leg (`run_legs`, `write_progress`); a stopped run's driver reads it (`read_result`) and records `invalid`.
 F2 no leg before E-stamps stamps a block at the clock (since AIP-0001; before it, one median-plus-one block took the chain back), and there a parent stamped near
    the clock fails the leg at once (`stamp_room_lost`).
 F3 `get_agc_block_range` is allowed on node 0 before the legs (`allow_block_range`): the forge's replayed-monero-work reads through it, the mining preset refuses it.
 F4 a half is joined by ADDRESS and waited for (`wait_star`); the legs' own 12-hour bans; leg C warms into a stated band; stamp-over-limit's margin follows the target.
 F5 the plan is priced from run 2's measured seconds, the halves of a split at once, and names its slow legs (`slow_legs`).

Loopback, one operator, LocalNet's free-difficulty profile only: agreement, never propagation. `[CANDIDATE]`; nothing here clears I-9. Every figure the plan prints is
`[ESTIMATE]` until the run measures it.
"""
from __future__ import annotations

import sys

sys.dont_write_bytecode = True      # --plan writes nothing, not even a __pycache__

import argparse
import concurrent.futures as cf
import copy
import json
import os
import platform
import re
import subprocess
import threading
import time
from datetime import datetime
from pathlib import Path

HERE = Path(__file__).resolve().parent
REPO = HERE.parents[1]
sys.path.insert(0, str(HERE))

RESULTS = REPO / "testnet" / "results" / "story-19-17"
RESULT_FILE = "pow_legs.json"
PROGRESS_FILE = "pow_legs.progress.json"      # written (atomically) by the run after EVERY leg: a run stopped or killed keeps each finished leg's record (F1)
LEG = "pow-legs"
MANIFEST = REPO / "genesis" / "MANIFEST.localnet.inputs"
GENESIS_SOURCE = REPO / "node" / "base_layer" / "core" / "src" / "blocks" / "genesis_block.rs"
LWMA_SOURCE = REPO / "node" / "base_layer" / "core" / "src" / "proof_of_work" / "lwma_diff.rs"
FORGE_KINDS = ("bad-pow", "below-target", "wrong-tag", "forged-merkle-path", "other-chain-id", "replayed-monero-work", "stamp-at-median", "stamp-over-limit")
TIER_OF = {"A": "invalid-blocks", "B": "withheld-branch", "C": "past-cap-above-one", "D": "stamp-pair", "E": "rise-cap"}      # agc_attack.POW_LEG_TIER, by letter
# The run order. Every block before E-stamps is BACK-DATED: after one block at the clock no block may go back (AIP-0001), every block from there costs real time, and the
# legs that need thousands of blocks could not run (run 3, 2026-12-11, failed that way). E-stamps' `limit` half, D's `limit` block and A's honest forge control (stamped
# at the template's stamp) are at the clock and run last.
LEG_ORDER = ("E-genesis", "B", "E-reorg", "C", "E-stay", "E-stamps", "D", "A")
# The blocks each leg stamps AT THE CLOCK on the shared chain (the forge's refused kinds never land): the schedule `clock_stamped_before` reads, and its test checks.
LEG_CLOCK_BLOCKS = {"E-stamps": ("half B's limit blocks, if half B wins the heal",), "D": ("the limit block",),
                    "A": ("the forge's honest control (stamped at the template's stamp)",)}
# This driver's own numbers live in ONE dict (a module-level integer would read as a node constant to test_liveness.Guard). Nothing here is a node constant: the
# rewind cap, the branch length and the root window come from `agc_node --print-constants`, the future-time limit and the median count from the miner's `--probe`,
# every target from the nodes' templates and the rise cap from the genesis manifest. The plan's LWMA mirror reads the window, the target time, the median count and
# the solve-time clamp from the manifest and `lwma_diff.rs` (an [ESTIMATE] model for the plan only; no judge uses it).
CFG = {
    "nodes": 10, "base_port": 28100, "memory_mb": 5200, "miner_light_mb": 256, "concurrent_miners": 2, "min_free_mb": 6500,
    "hashrate_default_hs": 160,        # [MEASURED] light-mode RandomX for one miner at half the server's logical CPUs: 167.7 H/s (run 2) and 147.4 H/s (run 3), 2026-12-11; the run measures it first
    "hashrate_seconds": 10, "budget_hours": 6,
    "per_batch_overhead_s": 5,         # [MEASURED run 2] a SAMPLED batch (a probe, the miner process, the wait for one tip, ten probes): 20 blocks at target 1 to 4 took 6 to 8 s
    "half_batch_overhead_s": 1,        # [MEASURED run 2] an unsampled batch of a half (leg C's half B: 1,560 blocks in 78 batches, 729.5 s, most of it hashing)
    "per_block_overhead_s": 0.1,       # [MEASURED run 2] a template, a submit and the relay: once a block
    "a_warmup_plan_blocks": 260,       # [MEASURED run 2] spacing:30 from the genesis reached a target of 4 near height 263 (the LWMA's integer steps over its window)
    "a_forge_call_s": 2.5,             # [MEASURED run 3] eight forge calls in about 17 s at a target of 4 (a miner process, a template, ten submits)
    "b_per_k_s": 45,                   # [MEASURED run 2] leg B: 224.7 s for its five values of k (a cut, k + 2 one-block batches, the heal, the logs and a sample)
    "c_recovery_s": 650,               # [MEASURED run 2] leg C after the halves: 1,382.2 s in all, 729.5 s of it mining; the rest the stuck reports and five repairs
    "e_reorg_fixed_s": 150,            # [ESTIMATE] one reorg of leg E: the control stopped (10.5 s measured), wiped and synced from genesis, restarted; a SIGKILL restart
    "clock_near_s": 3600,              # a parent stamped within this of the clock is "at the clock" (the back-dated chain is days behind it): `stamp_room_lost`
    "unban_retry_s": 3,                # a node console that did not take `unban-all-peers` is asked once more after this
    "ban_s": 43200,                    # the legs' own ban (12 h, the run's limit): agcnet's BAN_SECONDS (1 h) expired inside leg C in run 3 (node 5 "lost the race")
    "star_wait_s": 90,                 # how long a half's nodes may take to connect to its hub after the star dials
    "over_limit_min_s": 5,             # the forge's own default --over-limit-s; raised above the expected solve time at a high target (the stamp must still be over at submission)
    "reason_clip": 300,                # a verdict line's reasons on stdout are clipped to this many characters (the whole reasons are in the result)
    "mine_timeout_factor": 6,          # a miner call may take this many times its expected hashing time before it is a failure (and never less than agc_live's own limit)
    "timeout_rise_permille_without_cap": 2000,      # the timeout's rise assumption when no cap was read (no judge uses it)
    "target_time_s": 60, "stamp_margin_s": 30,       # a spacing batch must end this far under the clock plus the future-time limit
    "a_warmup_blocks": 40, "a_warmup_spacing": 30, "a_min_target": 4,
    "b_ks": (0, 1, 2, 3, 6), "b_spacing": 60, "b_settle_s": 15,
    "c_fork_band": (4, 8),             # leg C warms the shared chain into this band before its fork: E (ii)'s deep winner leaves the target in ITS higher band (48 to 96),
                                       # and C's bands are set from the fork's target, so without it C's winner would mine 1,560 blocks near 1,000 (F4, by reading)
    "c_spacing": (30, 60, 120), "c_resample": 20, "c_band_a": (0.5, 2.0), "c_band_b_factor": 4, "c_min_band": 2,
    "e_genesis_a": 2, "e_genesis_b": 4, "e_depth_small": 30, "e_depth_below_cap": 20, "e_winner_extra": 5, "e_loser_spacing": 60,
    "e_reorg_band": (4, 8),            # E (ii): the warm-up band the chain is held in before each reorg's fork (the loser then mines at spacing:60 from it)
    "e_stays": (100, 700), "e_majority": 6, "e_majority_share": (6, 10), "e_warmup_target": 4, "e_control_blocks": 30, "e_return_blocks": 20,
    "e_sample_all_every": 20, "e_stamp_blocks": 60, "e_band_up": 2,
    "e_stamps_band": (200, 400),       # E (i) and the honest control: a band in the multiplicative regime (floor(p * 1.010) > p + 1 from p = 200), reached by the warm-down
    "e_warmdown_spacing": (30, 60, 360),       # the warm-down controller: 360 s above the band (six target times: the LWMA's own solve-time clamp, so no slower spacing helps)
    "e_warm_max_batches": 100,
    "d_limit_margin_s": 5,
    "plan_fork_target": 4,             # [ESTIMATE] the target after the first warm-up, leg B's (the run reads the real one)
    "limit_pause_ms": 1100,            # a `limit` batch waits this long between blocks: two `limit` stamps in one second could fall at the median
    "one_block_batch_s": 3,            # [ESTIMATE] a block mined alone (E-stay, E (i)): a probe, a miner process and its light cache, the wait for the next miner
    "batch": 20, "settle_s": 180, "heal_timeout_s": 600, "dial_after_s": 100, "sync_timeout_s": 1800, "probe_timeout_s": 60, "forge_timeout_s": 900,
    "final_blocks": 3, "up_wait_s": 3600, "run_timeout_h": 12, "hashrate_timeout_s": 600, "constants_timeout_s": 120,
}
PORTS = [CFG["base_port"], CFG["base_port"] + 1, CFG["base_port"] + 2] + [p for i in range(CFG["nodes"]) for p in
                                                                         (CFG["base_port"] + 100 + 10 * i, CFG["base_port"] + 101 + 10 * i, CFG["base_port"] + 102 + 10 * i)]
FEATURES = "localnet-free-difficulty"
NODE_EXTRA_FEATURES = "localnet-foundation-signer"      # what `up.sh --build` adds to every node (testnet/scripts/up.sh); the forge is built with the same set
UP_ENV = {"AGC_LOCALNET_FREE_DIFFICULTY": "1", "AGC_CARGO_FLAGS": f"--features {FEATURES}"}
PROCESSES = ("a regtest monerod and 10 agc_node processes built with --features localnet-free-difficulty and started with AGC_LOCALNET_FREE_DIFFICULTY=1 "
             "(tmux session agc-testnet, testnet/run/); agc_miner (light mode) and agc_pow_forge, one or two at a time")
COMMAND = "bash testnet/scripts/down.sh && python3 testnet/scripts/pow_legs.py"
FOREIGN_NOTE = ("ports 28100..28292 are the plan of `testnet/scripts/lib.sh` and of every ten-node leg: never run beside any of them, a automated development run or another leg "
                "(`free -m` must show at least min_free_mb available); the server, no other loop (hand-off #8 section 2.2)")
PRICING = ("F5 (2026-12-11): the seconds of run 2 (testnet/results/story-19-17/runs-2026-12-11/run2-full-result.json: a sampled 20-block batch 6 to 8 s, leg B "
           "224.7 s, leg C 1,382.2 s of which 729.5 s mining) and the hashrates of runs 2 and 3 (167.7 and 147.4 H/s); the halves of a split priced by the slower "
           "half; every other figure [ESTIMATE]. Run 3's plan said 463 min at 147.4 H/s (it summed the halves and priced a block at 0.5 s)")
SCOPE = "Loopback, one operator, LocalNet's free-difficulty profile only: agreement, never propagation. [CANDIDATE]; nothing here clears I-9."
NOT_RUN_NO_CAP = "Story 19.3's cap is not in the genesis manifest: leg E is not run (legs A to D run)"


# ---------------------------------------------------------------------------------------------------------------------------------------------
# pure: the cap, read and mirrored (D-857 (a); `capped_rise` in target_difficulty_window.rs)
# ---------------------------------------------------------------------------------------------------------------------------------------------
def cap_permille_from_manifest(text: str) -> int | None:
    """PURE. Story 19.3's rise cap as the genesis manifest carries it (`constant.AGC_DIFFICULTY_RISE_CAP_PERMILLE = 1010`), or None when the line is absent."""
    m = re.search(r"^constant\.AGC_DIFFICULTY_RISE_CAP_PERMILLE\s*=\s*([0-9_]+)\s*$", text, re.M)
    return int(m.group(1).replace("_", "")) if m else None


def manifest_constants(text: str) -> dict[str, int]:
    """PURE. Every integer `constant.NAME = N` line of a genesis manifest (the plan's figures; the run reads the node's own: `--print-constants`, `--probe`)."""
    return {m.group(1): int(m.group(2).replace("_", "")) for m in re.finditer(r"^constant\.([A-Za-z_0-9]+)\s*=\s*([0-9_]+)\s*$", text, re.M)}


def lwma_ratio_from_source(text: str) -> int | None:
    """PURE. `LWMA_MAX_BLOCK_TIME_RATIO` as `lwma_diff.rs` defines it (the LWMA's solve-time clamp, in target times), or None. The plan's mirror only."""
    m = re.search(r"pub const LWMA_MAX_BLOCK_TIME_RATIO:\s*u64\s*=\s*([0-9_]+);", text)
    return int(m.group(1).replace("_", "")) if m else None


def capped_rise(parent: int, lwma: int, permille: int) -> int:
    """PURE. The node's rule (Story 19.3): the next target is at most max(floor(p * permille / 1000), p + 1)."""
    return min(lwma, max(parent * permille // 1000, parent + 1))


def cap_bound(parent: int, permille: int, steps: int = 1) -> int:
    """PURE. The highest target `steps` blocks above a parent of `parent` may name under the cap."""
    p = parent
    for _ in range(steps):
        p = max(p * permille // 1000, p + 1)
    return p


def mult_regime(parent: int, permille: int) -> bool:
    """PURE. True where the cap's multiplicative bound is above the +1 floor (floor(p * permille / 1000) > p + 1): only a step at the bound HERE is evidence that the
    multiplicative cap bound. Below it (p < 200 at 1,010) the bound is p + 1, which a natural LWMA step reaches as well."""
    return parent * permille // 1000 > parent + 1


def mult_threshold(permille: int) -> int:
    """PURE. The smallest target in the multiplicative regime. A cap not above 1 has none (the loop would never end): a ValueError naming it."""
    if permille <= 1000:
        raise ValueError(f"a rise cap of {permille} permille is not a cap above 1: it has no multiplicative regime")
    p = 1
    while not mult_regime(p, permille):
        p += 1
    return p


def cap_upper_series(start: int, blocks: int, permille: int) -> list[int]:
    """PURE. The targets of `blocks` blocks when the cap binds at every one, from a parent target of `start`: the plan's upper bound for a stay."""
    out, p = [], start
    for _ in range(blocks):
        p = cap_bound(p, permille)
        out.append(p)
    return out


def blocks_to_rise(start: int, factor: int, permille: int) -> int:
    """PURE. Blocks the cap needs, binding at every one, to take a target from `start` to `start * factor` or more."""
    p, n, goal = max(1, start), 0, max(1, start) * factor
    while p < goal:
        p = cap_bound(p, permille)
        n += 1
    return n


def stay_needs_mult(start: int, blocks: int, permille: int) -> bool:
    """PURE. Whether a stay of `blocks` from a target of `start` can reach the multiplicative regime at all (the cap binding at every block): only such a stay is
    gated on a `mult` count above zero. A short stay from a small target stays in the +1 floor regime, and says so."""
    parents = [start] + cap_upper_series(start, blocks, permille)[:-1]
    return any(mult_regime(p, permille) for p in parents)


# ---------------------------------------------------------------------------------------------------------------------------------------------
# pure: the plan's LWMA mirror ([ESTIMATE]: the plan's arithmetic only; never a judge)
# ---------------------------------------------------------------------------------------------------------------------------------------------
def median_of(stamps: list[int]) -> int:
    """PURE. The median as `miner_stamp::median_stamp` takes it (the middle of an odd count, the floor of the two middles' mean of an even one)."""
    s = sorted(stamps)
    mid = len(s) // 2
    return s[mid] if len(s) % 2 else (s[mid - 1] + s[mid]) // 2


def lwma_next(entries: list[tuple[int, int]], target_time: int, max_block_time: int) -> int | None:
    """PURE. `lwma_diff.rs` `raw_difficulty` with every backoff modifier 1 (POW_BACKOFF_DISABLED on LocalNet): the window's (stamp, target) entries, oldest first; a
    stamp not above the previous one counts as one second after it; each solve time clamped at `max_block_time`. None with fewer than two entries."""
    if len(entries) <= 1:
        return None
    n = len(entries) - 1
    ave = sum(t for _, t in entries[1:]) // n
    prev, weighted = entries[0][0], 0
    for i, (s, _) in enumerate(entries[1:]):
        this = s if s > prev else prev + 1
        weighted += min(this - prev, max_block_time) * (i + 1)
        prev = this
    return ave * (n * (n + 1) * target_time // 2) // weighted


def seed_state(target: int, k: dict, stamp0: int, clock: float) -> dict:
    """PURE. A chain the plan starts a leg from: a full window at `target`, stamped `target_time` apart from `stamp0`."""
    return {"entries": [(stamp0 + i * k["target_time"], target) for i in range(k["window"] + 1)], "clock": float(clock)}


def simulate(state: dict, modes: list[str], k: dict, permille: int, hashrate: float) -> list[dict]:
    """PURE but for `state`, which it advances. Each block: the LWMA figure over the window, the cap over the parent's target, the stamp of its mode (`spacing:S`,
    `median-plus-one`, `limit:M` or `template` at the plan's clock), and the clock advanced by its hashes at `hashrate` and the per-block overhead. Each row says whether the cap
    bound and in which regime. A stamp the node would refuse is a ValueError (`lowest_stamp`), so a plan the run could not mine is never printed."""
    rows = []
    for mode in modes:
        e = state["entries"]
        parent = e[-1][1]
        raw = lwma_next(e[-(k["window"] + 1):], k["target_time"], k["max_block_time"])
        nxt = max(k["min"], 1) if raw is None else max(k["min"], capped_rise(parent, raw, permille))
        bound = raw is not None and raw >= cap_bound(parent, permille)
        stamps = [s for s, _ in e][-k["median_count"]:]
        med, low = median_of(stamps), lowest_stamp(median_of(stamps), max(stamps), k["ftl"])
        if mode.startswith("spacing:"):
            stamp = stamps[-1] + int(mode.split(":")[1])
            if stamp <= med:      # what `fit_batch` makes of it in the run
                stamp = med + 1
        elif mode == "median-plus-one":
            stamp = med + 1
        elif mode == "template":
            stamp = max(int(state["clock"]), low)
        elif mode.startswith("limit"):
            stamp = int(state["clock"]) + k["ftl"] - int(mode.split(":")[1] if ":" in mode else CFG["d_limit_margin_s"])
        else:
            raise ValueError(f"the plan cannot model the stamp mode {mode!r}")
        if stamp < low:
            raise ValueError(f"the plan stamps {mode} at {stamp}, and the lowest stamp allowed is {low} (median {med}, highest {max(stamps)}): the node would refuse it")
        state["clock"] += nxt / max(hashrate, 1e-9) + CFG["per_block_overhead_s"]
        e.append((stamp, nxt))
        del e[:-(k["window"] + 1)]
        rows.append({"target": nxt, "parent": parent, "mode": mode, "bound": bound, "regime": "mult" if mult_regime(parent, permille) else "floor"})
    return rows


def simulate_warm_to(state: dict, band: tuple[int, int], spacings: tuple[int, int, int], k: dict, permille: int, hashrate: float) -> list[dict]:
    """PURE but for `state`. The run's `warm_to`, mirrored: while the target is out of `band`, one batch at the controller's spacing."""
    rows: list[dict] = []
    for _ in range(CFG["e_warm_max_batches"]):
        t = state["entries"][-1][1]
        if band[0] <= t <= band[1]:
            return rows
        rows += simulate(state, [f"spacing:{spacing_for(t, band, spacings)}"] * CFG["batch"], k, permille, hashrate)
    return rows


def simulate_level_out(state: dict, k: dict, permille: int, hashrate: float) -> list[dict]:
    """PURE but for `state`. The run's `level_out`, mirrored: one window at the target time when `median-plus-one` would be refused, else nothing."""
    stamps = [s for s, _ in state["entries"]][-k["median_count"]:]
    if plus_one_allowed(median_of(stamps), max(stamps), k["ftl"]):
        return []
    return simulate(state, [f"spacing:{CFG['target_time_s']}"] * k["median_count"], k, permille, hashrate)


def first_mult_binding(rows: list[dict]) -> int | None:
    """PURE. The 1-based block at which the cap first binds in the multiplicative regime, or None."""
    return next((i + 1 for i, r in enumerate(rows) if r["bound"] and r["regime"] == "mult"), None)


# ---------------------------------------------------------------------------------------------------------------------------------------------
# pure: the stamps
# ---------------------------------------------------------------------------------------------------------------------------------------------
def genesis_stamp_from_source(text: str) -> int | None:
    """PURE. LocalNet's genesis stamp as the plan reads it from `genesis_block.rs` (its RFC 2822 date), or None when it is absent or does not parse; the run reads it
    from the node (`--probe`'s parents at tip 0)."""
    m = re.search(r'parse_from_rfc2822\("([^"]+)"\)', text)
    if not m:
        return None
    try:
        return int(datetime.strptime(m.group(1), "%d %b %Y %H:%M:%S %z").timestamp())
    except ValueError:
        return None


def stamp_room_blocks(genesis_stamp: int, now: int, future_time_limit: int, spacing: int) -> int:
    """PURE. How many blocks at `spacing` seconds a chain stamped from the genesis can take before its stamps reach the clock plus the limit."""
    return max(0, (now + future_time_limit - genesis_stamp) // max(1, spacing))


def lowest_stamp(median: int, highest: int, future_time_limit: int) -> int:
    """PURE. The lowest stamp the node accepts (AIP-0001): one above the median of the last parents, and at most the future-time limit below the highest of them."""
    return max(median + 1, highest - future_time_limit)


def plus_one_allowed(median: int, highest: int, future_time_limit: int) -> bool:
    """PURE. Whether a block at `median-plus-one` is accepted: false where the last parents' stamps lie so far apart that the other bound is the higher one."""
    return lowest_stamp(median, highest, future_time_limit) == median + 1


def fit_batch(mode: str, last_stamp: int, now: int, future_time_limit: int, margin: int, blocks: int, median: int | None = None, highest: int | None = None) -> tuple[str, int]:
    """PURE. The stamp mode and the block count a batch may use. A `spacing:S` batch must end at least `margin` seconds under the clock plus the limit; when it would not,
    the batch is cut to what fits, and when not one block fits, ONE block at the `template`'s stamp, which the node always accepts. When `last + S` would be at or under
    the `median` (the miner refuses such a stamp, `miner_stamp.rs` `stamp_for`, it does not clamp it), ONE block at `median-plus-one`, or at the `template`'s stamp where
    the `highest` parent is too far above the median for that (AIP-0001). There is no way back from a parent at the clock: a batch after one goes on from it, in real
    time, and `stamp_room_lost` stops a leg that cannot afford that. Every other mode is the node's own bound and passes unchanged. A count of zero or less is returned
    as it is (the caller mines nothing)."""
    m = re.fullmatch(r"spacing:(\d+)", mode)
    if not m or blocks <= 0:
        return mode, blocks
    s = int(m.group(1))
    if median is not None and last_stamp + s <= median:
        high = last_stamp if highest is None else highest
        return ("median-plus-one" if plus_one_allowed(median, high, future_time_limit) else "template"), 1
    room = (now + future_time_limit - margin - last_stamp) // max(1, s)
    if room >= blocks:
        return mode, blocks
    if room >= 1:
        return mode, room
    return "template", 1


def stamp_room_lost(highest: int | None, now: int) -> str | None:
    """PURE. The guard the driver checks after each batch before E-stamps (F2): when the HIGHEST of the last parents is within `clock_near_s` of the clock, the
    back-dated stamp room is LOST for good (AIP-0001: a stamp is at most the future-time limit below the highest parent, so no later block goes back, and every block
    costs real time at a target the LWMA holds near the hash rate times 60 s). One such block is enough; the median no longer matters. The reason, or None."""
    if highest is None or highest <= now - CFG["clock_near_s"]:
        return None
    return (f"the highest stamp of the last parents ({highest}) is within {CFG['clock_near_s']} s of the clock ({now}): the back-dated stamp room is lost before "
            "E-stamps, so every block from here costs real time (run 3's failure); the leg is invalid at once")


def stamp_of(mode: str, parents: list[int], now: int, future_time_limit: int, median_count: int) -> int:
    """PURE. The stamp `agc_miner --stamp MODE` (miner_stamp.rs `stamp_for`) or the forge's honest control (`clock`, as `template`: max(now, the lowest stamp)) gives
    a block on `parents`, for `stamp_walk`. A stamp the node would refuse is a ValueError, as the miner refuses it."""
    window = parents[-median_count:]
    med = median_of(window)
    low = lowest_stamp(med, max(window), future_time_limit)
    if mode in ("clock", "template"):
        return max(now, low)
    if mode == "median-plus-one":
        st = med + 1
    elif mode.startswith("limit"):
        st = now + future_time_limit - int(mode.split(":")[1] if ":" in mode else CFG["d_limit_margin_s"])
    elif mode.startswith("spacing:"):
        st = parents[-1] + int(mode.split(":")[1])
    else:
        raise ValueError(f"no stamp mode {mode!r}")
    if st < low or st > now + future_time_limit:
        raise ValueError(f"--stamp {mode} gives {st}: the node would refuse it (median {med}, highest {max(window)}, limit {now + future_time_limit})")
    return st


def stamp_walk(parents: list[int], batches: list[tuple[str, int]], now: int, future_time_limit: int, median_count: int, margin: int) -> list[dict]:
    """PURE. The stamps a schedule of batches gives, as `mine_batch` mines them: each `(mode, blocks)` batch cut by `fit_batch` (with the parents' median and highest), each block
    stamped as the miner stamps it, the clock held at `now` (a worst case: the run's clock only moves on). Each row: the mode used, the stamp, the highest of the
    window after it and whether `stamp_room_lost` fires. A stamp the node would refuse is a ValueError. Shows F2's schedule: the room is lost with the first
    block at the clock, and not before."""
    chain, rows = list(parents), []
    for mode, blocks in batches:
        left = blocks
        while left > 0:
            window = chain[-median_count:]
            m, n = (mode, 1) if mode == "clock" else fit_batch(mode, chain[-1], now, future_time_limit, margin, left, median_of(window), max(window))
            for _ in range(n):
                st = stamp_of(m, chain, now, future_time_limit, median_count)
                chain.append(st)
                high = max(chain[-median_count:])
                rows.append({"asked": mode, "mode": m, "stamp": st, "highest_after": high, "room_lost": stamp_room_lost(high, now) is not None})
            left -= n
    return rows


def clock_stamped_before(order: tuple[str, ...] | list[str], until: str = "E-stamps") -> list[tuple[str, str]]:
    """PURE. The blocks the legs before `until` (in the run's `order`) stamp at the clock on the shared chain, from `LEG_CLOCK_BLOCKS`: (leg, what)."""
    out = []
    for name in order:
        if name == until:
            break
        out += [(name, w) for w in LEG_CLOCK_BLOCKS.get(name, ())]
    return out


def spacing_for(target: int, band: tuple[int, int], spacings: tuple[int, int, int] | None = None) -> int:
    """PURE. Leg C's controller: the stamp spacing that steers a target into `band` (low, high): fast below it, the target time in it, slow above it."""
    lo, mid, hi = spacings or CFG["c_spacing"]
    if target < band[0]:
        return lo
    if target > band[1]:
        return hi
    return mid


def bands_for(fork_target: int) -> dict:
    """PURE. Leg C's two bands from the target at the fork, as the run reads it: half A's band holds the fork's target (so A does not climb), half B's is at least
    `c_band_b_factor` times A's; both at least `c_min_band`."""
    lo_f, hi_f = CFG["c_band_a"]
    a = (max(CFG["c_min_band"], int(fork_target * lo_f)), max(CFG["c_min_band"] * 2, int(round(fork_target * hi_f))))
    b = (a[1] * CFG["c_band_b_factor"], a[1] * CFG["c_band_b_factor"] * 2)
    return {"a": a, "b": b}


def stay_schedule(blocks: int, majority: list[int], honest: list[int], share: tuple[int, int] | None = None) -> list[tuple[int, str]]:
    """PURE. Leg E (iv): who mines each block of a stay and how it is stamped. Of every `share[1]` blocks `share[0]` are the majority's (`median-plus-one`), the rest the
    honest nodes' (`spacing:60`); each side's nodes take their turns in order. Either side empty is a ValueError naming the setting."""
    num, den = share or CFG["e_majority_share"]
    if not majority or not honest:
        raise ValueError(f"leg E (iv) needs a majority and at least one honest node: majority {majority}, honest {honest} (CFG e_majority {CFG['e_majority']} of "
                         f"{CFG['nodes']} nodes)")
    out, im, ih = [], 0, 0
    for n in range(blocks):
        if n % den < num:
            out.append((majority[im % len(majority)], "median-plus-one"))
            im += 1
        else:
            out.append((honest[ih % len(honest)], f"spacing:{CFG['target_time_s']}"))
            ih += 1
    return out


def parse_legs(text: str | None) -> list[str]:
    """PURE. `--legs`: case-insensitive, comma-separated, each a letter of A to E (E is all of its parts) or one leg of `LEG_ORDER` by name (`E-reorg`, DW-2362:
    a part of E without the five hours of E-stay); anything else is a ValueError naming it, and so is E-stamps without E-stay, whose end is the target it starts from."""
    names = {n.upper(): n for n in (*TIER_OF, *LEG_ORDER)}
    asked = [x.strip().upper() for x in (text or "A,B,C,D,E").split(",") if x.strip()]
    bad = [x for x in asked if x not in names]
    if bad or not asked:
        raise ValueError(f"--legs: unknown leg(s) {bad or [text]}; the legs are {', '.join(TIER_OF)}, or by name {', '.join(LEG_ORDER)}")
    wanted = [names[x] for x in asked]
    if "E-stamps" in wanted and not {"E", "E-stay"} & set(wanted):
        raise ValueError("--legs: E-stamps starts from the target E-stay leaves: ask for E-stay too")
    return list(dict.fromkeys(wanted))


def leg_asked(name: str, asked: list[str]) -> bool:
    """PURE. Is the leg `name` of `LEG_ORDER` among the legs asked for, by its letter or by its own name?"""
    return name in asked or name[0] in asked


def block_timeout(target: int, blocks: int, permille: int | None, hashrate: float, pause_s: float = 0.0) -> float:
    """PURE. The time a miner call may take: its expected hashes (each block at most the cap's bound above the last) at `hashrate`, times `mine_timeout_factor`, plus
    its pauses; never less than agc_live.mine's own limit (max(120, 60 a block))."""
    per = permille or CFG["timeout_rise_permille_without_cap"]
    hashes = sum(cap_upper_series(max(1, target), max(1, blocks), per))
    return max(120.0, 60.0 * blocks, hashes / max(hashrate, 1e-9) * CFG["mine_timeout_factor"] + blocks * (pause_s + CFG["per_block_overhead_s"]))


# ---------------------------------------------------------------------------------------------------------------------------------------------
# pure: the plan
# ---------------------------------------------------------------------------------------------------------------------------------------------
def plan_figures(manifest: dict, lwma_ratio: int | None) -> dict | None:
    """PURE. The node figures the plan's LWMA mirror needs, from the manifest and `lwma_diff.rs`, or None when one is missing."""
    k = {"target_time": manifest.get("target_time"), "window": manifest.get("difficulty_block_window") or manifest.get("AGC_DIFFICULTY_BLOCK_WINDOW"),
         "ftl": manifest.get("future_time_limit"), "median_count": manifest.get("median_timestamp_count"), "min": manifest.get("min_difficulty")}
    if not all(k.values()) or not lwma_ratio:
        return None
    k["max_block_time"] = k["target_time"] * lwma_ratio
    return k


def leg_arithmetic(hashrate: float, permille: int | None, rewind: int, root_window: int, genesis_stamp: int, now: int, ftl: int, k: dict | None = None) -> list[dict]:
    """PURE. Per leg: blocks, expected hashes (a block costs about its target), the back-dated stamp seconds it uses, and minutes, priced from run 2's MEASURED
    seconds (F5, 2026-12-11: `per_batch_overhead_s` for a sampled batch, `half_batch_overhead_s` for a half's unsampled one, `per_block_overhead_s`, the
    first warm-up's length, leg B's seconds per k, leg C's recovery, leg A's forge calls) and `[ESTIMATE]` where no run measured it (`e_reorg_fixed_s`, `one_block_batch_s`).
    The two halves of a split mine AT ONCE, each with its own miner: such a leg is priced by its slower half, not by the sum (the plan of run 3 summed them).
    Legs A to D always; leg E only with a cap (`permille`) and the LWMA figures (`k`). Leg E's stays, the warm-down after them, E (i), leg D and leg A are priced
    through the LWMA mirror (`simulate`), each from the target the leg before it leaves. Leg B holds the first warm-up; leg A is last (AIP-0001)."""
    t0 = CFG["plan_fork_target"]
    bands = bands_for(t0)
    per_block, per_batch, half_batch, batch = CFG["per_block_overhead_s"], CFG["per_batch_overhead_s"], CFG["half_batch_overhead_s"], CFG["batch"]
    hr = max(hashrate, 1e-9)
    import agc_attack as AT      # its import starts nothing: the network object is built by the run
    loser, winner = AT.past_cap_depths(rewind, root_window)
    legs = []
    e = bool(permille and permille > 1000 and k)      # a cap read that is not above 1 is plan_problems' refusal, never priced (mult_threshold has no answer for it)

    def mid(band: tuple[int, int]) -> float:
        return (band[0] + band[1]) / 2

    def warm_cost(from_target: float, band: tuple[int, int]) -> tuple[int, float]:
        """A warm-up into `band` from a chain steady at `from_target`: (blocks, hashes), through the LWMA mirror when its figures were read (a warm-DOWN is not
        bound by the rise cap); else two batches at the band's top [ESTIMATE]."""
        if band[0] <= from_target <= band[1]:
            return 0, 0.0
        if not k:
            return 2 * batch, 2 * batch * band[1]
        rows = simulate_warm_to(seed_state(int(from_target), k, genesis_stamp, now), band, CFG["c_spacing"], k, permille if e else CFG["timeout_rise_permille_without_cap"], hr)
        return len(rows), float(sum(x["target"] for x in rows))

    def half_s(blocks: int, target: float, one_by_one: bool = False) -> float:
        """One half of a split: its hashing, its blocks and its batches (a half samples nothing; one block a batch when mined block by block)."""
        nb = blocks if one_by_one else -(-blocks // batch)
        return blocks * target / hr + blocks * per_block + nb * (CFG["one_block_batch_s"] if one_by_one else half_batch)

    def leg(name: str, blocks: int, hashes: float, stamp_s: int, note: str, batches: int | None = None, seconds: float | None = None, **extra) -> None:
        """`seconds` given: the leg's time as priced by the caller (halves at once, a measured fixed part); else hashing plus the overheads of SAMPLED batches."""
        nb = -(-blocks // batch) if batches is None else batches
        sec = (hashes / hr + blocks * per_block + nb * per_batch) if seconds is None else seconds
        legs.append({"leg": name, "blocks": blocks, "batches": nb, "hashes": int(hashes), "minutes": round(sec / 60, 1), "stamp_seconds": stamp_s, "note": note, **extra})

    if not e:
        legs.append({"leg": "E", "blocks": 0, "batches": 0, "hashes": 0, "minutes": 0.0, "stamp_seconds": 0, "note": NOT_RUN_NO_CAP if not permille else
                     "the plan's LWMA figures (target_time, difficulty_block_window, future_time_limit, median_timestamp_count, min_difficulty, "
                     "LWMA_MAX_BLOCK_TIME_RATIO) were not read: leg E is not priced", "not_run": True})
    if e:
        ga, gb = CFG["e_genesis_a"], CFG["e_genesis_b"]
        leg("E-genesis", ga + gb, (ga + gb) * 2, (ga + gb) * 120,
            f"block 1 replaced ({ga} against {gb} blocks from the genesis); a control node header-synced from genesis, then restarted with its own arguments, and a "
            f"SIGKILL restart of a loser (the fixed part {CFG['e_reorg_fixed_s']} s [ESTIMATE])", batches=4,
            seconds=max(half_s(ga, 1), half_s(gb, 2)) + 3 * per_batch + CFG["e_reorg_fixed_s"])
    wb = CFG["a_warmup_plan_blocks"]
    a_warm = sum(min(t0, 1 + i * (t0 - 1) // max(1, wb)) for i in range(wb))
    a_batches = -(-wb // CFG["a_warmup_blocks"])
    b_blocks = sum(k_ + 1 for k_ in CFG["b_ks"]) + len(CFG["b_ks"])
    leg("B", wb + b_blocks, a_warm + b_blocks * t0, wb * CFG["a_warmup_spacing"] + b_blocks * CFG["b_spacing"],
        f"a warm-up of about {wb} blocks at spacing:{CFG['a_warmup_spacing']} to a target of {CFG['a_min_target']} or more (measured, run 2: the LWMA's integer steps); "
        f"then k in {list(CFG['b_ks'])}: k withheld blocks, one honest block and one deciding block each, at "
        f"spacing:{CFG['b_spacing']}; {CFG['b_per_k_s']} s a k (measured, run 2: 224.7 s for the five)", batches=a_batches + b_blocks,
        seconds=(a_warm + b_blocks * t0) / hr + wb * per_block + a_batches * per_batch + len(CFG["b_ks"]) * CFG["b_per_k_s"], warm_blocks=wb)
    if e:
        deep = rewind - CFG["e_depth_below_cap"]
        rb = bands_for(mid(CFG["e_reorg_band"]))["b"]
        depths = (CFG["e_depth_small"], deep)
        warms = [warm_cost(t0, CFG["e_reorg_band"]), warm_cost(rb[1], CFG["e_reorg_band"])]      # the first from leg B's target, the second from the first winner's band
        warm_blocks, warm_hashes = sum(w_[0] for w_ in warms), sum(w_[1] for w_ in warms)
        e_reorg_blocks = sum(2 * d + CFG["e_winner_extra"] for d in depths)
        sec = (warm_hashes / hr + warm_blocks * per_block + -(-warm_blocks // batch) * per_batch
               + sum(max(half_s(d, mid(CFG["e_reorg_band"])), half_s(d + CFG["e_winner_extra"], mid(rb))) + 4 * per_batch + CFG["e_reorg_fixed_s"] for d in depths))
        leg("E-reorg", e_reorg_blocks + warm_blocks,
            sum(d * mid(CFG["e_reorg_band"]) + (d + CFG["e_winner_extra"]) * mid(rb) for d in depths) + warm_hashes,
            (e_reorg_blocks + warm_blocks) * CFG["c_spacing"][2],
            f"after a warm-up to band {CFG['e_reorg_band']}, reorgs of {CFG['e_depth_small']} and {deep} (MAX_REWIND_DEPTH - {CFG['e_depth_below_cap']}): the loser "
            f"at spacing:{CFG['e_loser_spacing']}, the winner {CFG['e_winner_extra']} blocks longer and held in leg C's higher band {rb} (a fixed spacing:30 would double the "
            "target every window, about 90 blocks); the halves mine at once; a control node header-synced from genesis (then restarted with its own arguments) and a "
            f"SIGKILL restart after each ({CFG['e_reorg_fixed_s']} s [ESTIMATE])", seconds=sec, depths=list(depths), winner_extra=CFG["e_winner_extra"])
    cw_blocks, cw_hashes = warm_cost(bands_for(mid(CFG["e_reorg_band"]))["b"][1] if e else t0, CFG["c_fork_band"])      # from E (ii)'s deep winner's band
    bands = bands_for(mid(CFG["c_fork_band"]))
    c_hashes = loser * mid(bands["a"]) + winner * mid(bands["b"]) + cw_hashes
    leg("C", loser + winner + cw_blocks, c_hashes, (loser + winner + cw_blocks) * CFG["c_spacing"][2],
        f"the loser {loser} blocks in band {bands['a']}, the winner {winner} in band {bands['b']} (agc_attack.past_cap_depths of MAX_REWIND_DEPTH {rewind} and "
        f"ROOT_WINDOW_LEN {root_window}), the halves at once (measured, run 2: 729.5 s for both at bands (3, 12) and (48, 96)); then the stuck reports and the five "
        f"repairs, {CFG['c_recovery_s']} s (measured, run 2); first a warm-up of {cw_blocks} blocks into band {CFG['c_fork_band']}",
        seconds=cw_hashes / hr + cw_blocks * per_block + -(-cw_blocks // batch) * per_batch
        + max(half_s(loser, mid(bands["a"])), half_s(winner, mid(bands["b"]))) + CFG["c_recovery_s"] + 2 * per_batch, halves=[loser, winner], warm_blocks=cw_blocks)
    d_from = bands["b"][1]
    if e:
        st = seed_state(bands["b"][1], k, genesis_stamp, now)      # [ESTIMATE] the chain leg C's winner leaves: steady at the top of its band
        thr = mult_threshold(permille)
        stay_rows, notes, binding = [], [], {}
        for stay in CFG["e_stays"]:
            w = simulate_warm_to(st, (CFG["e_warmup_target"], CFG["e_warmup_target"] * CFG["e_band_up"]), CFG["c_spacing"], k, permille, hashrate)
            w += simulate_level_out(st, k, permille, hashrate)
            start = st["entries"][-1][1]
            sched = stay_schedule(stay, list(range(CFG["e_majority"])), list(range(CFG["e_majority"], CFG["nodes"])))
            r = simulate(st, [m for _, m in sched], k, permille, hashrate)
            back = simulate(st, [f"spacing:{CFG['target_time_s']}"] * CFG["e_return_blocks"], k, permille, hashrate)
            stay_rows += w + r + back
            mult, floor = sum(1 for x in r if x["bound"] and x["regime"] == "mult"), sum(1 for x in r if x["bound"] and x["regime"] == "floor")
            binding[str(stay)] = {"first_mult_binding": first_mult_binding(r), "mult": mult, "floor": floor, "start_target": start, "end_target": r[-1]["target"],
                                  "gated_on_mult": stay_needs_mult(start, stay, permille), "hashes": sum(x["target"] for x in r)}
            upper = cap_upper_series(start, stay, permille)[-1]
            notes.append(f"stay {stay} from a target of {start}: the mirror ends at {r[-1]['target']} with {mult} blocks at the multiplicative bound and {floor} at the +1 "
                         f"floor (the cap binding at every block would end at {upper}: +1 a block up to {thr}, then x{permille / 1000:.3f}"
                         + ("" if binding[str(stay)]["gated_on_mult"] else f"; this stay stays below {thr}, in the +1 floor regime, so it is NOT gated on a `mult` count")
                         + ")")
        wd = simulate_warm_to(st, CFG["e_stamps_band"], CFG["e_warmdown_spacing"], k, permille, hashrate)
        ctrl = simulate(st, [f"spacing:{CFG['target_time_s']}"] * CFG["e_control_blocks"], k, permille, hashrate)
        rows = stay_rows + wd + ctrl
        stamp_s = sum(int(m.split(":")[1]) for m in (x["mode"] for x in rows) if m.startswith("spacing:"))
        one_by_one_blocks = sum(CFG["e_stays"]) + CFG["e_control_blocks"]
        batched = len(rows) - one_by_one_blocks
        stay_s = (sum(x["target"] for x in rows) / hr + len(rows) * per_block + one_by_one_blocks * CFG["one_block_batch_s"]
                  + (one_by_one_blocks // CFG["e_sample_all_every"] + -(-batched // batch)) * per_batch)
        leg("E-stay", len(rows), sum(x["target"] for x in rows), stamp_s,
            "; ".join(notes) + f"; then the warm-down to E (i)'s band {CFG['e_stamps_band']} ({len(wd)} blocks at the controller's spacings "
            f"{CFG['e_warmdown_spacing']}, from {wd[0]['parent'] if wd else 'the band'}, {sum(x['target'] for x in wd)} hashes) and the honest control "
            f"({CFG['e_control_blocks']} at spacing:60, in the multiplicative regime). {blocks_to_rise(CFG['e_warmup_target'], 1000, permille)} blocks of a cap "
            f"binding at every block take a target of {CFG['e_warmup_target']} a thousandfold (the +1 floor is slow below {thr}, then x{permille / 1000:.3f} compounds)",
            batches=one_by_one_blocks + -(-batched // batch), seconds=stay_s, binding=binding, warm_down_hashes=sum(x["target"] for x in wd))
        w = simulate_warm_to(st, CFG["e_stamps_band"], CFG["e_warmdown_spacing"], k, permille, hashrate) + simulate_level_out(st, k, permille, hashrate)
        sa, sb = copy.deepcopy(st), copy.deepcopy(st)
        ra = simulate(sa, ["median-plus-one"] * CFG["e_stamp_blocks"], k, permille, hashrate)
        rb2 = simulate(sb, [f"limit:{CFG['d_limit_margin_s']}"] * CFG["e_stamp_blocks"], k, permille, hashrate)
        fa = first_mult_binding(ra)
        ma = sum(1 for x in ra if x["bound"] and x["regime"] == "mult")
        sec = (sum(x["target"] for x in w) / hr + len(w) * per_block + -(-len(w) // batch) * per_batch
               + max(sum(x["target"] for x in ra) / hr + len(ra) * (per_block + CFG["one_block_batch_s"]) + len(ra) // CFG["e_sample_all_every"] * per_batch,
                     half_s(len(rb2), sum(x["target"] for x in rb2) / max(1, len(rb2))) + len(rb2) * CFG["limit_pause_ms"] / 1000))
        leg("E-stamps", len(w) + 2 * CFG["e_stamp_blocks"], sum(x["target"] for x in w + ra + rb2),
            sum(int(x["mode"].split(":")[1]) for x in w if x["mode"].startswith("spacing:")),
            f"from band {CFG['e_stamps_band']} (start {st['entries'][-1][1]}): two halves of {CFG['e_stamp_blocks']} blocks at once, median-plus-one (block by block) "
            f"against limit; [ESTIMATE] half A's cap is expected to bind multiplicatively from its block {fa} and at {ma} of its {CFG['e_stamp_blocks']} blocks (the LWMA "
            f"mirror of lwma_diff.rs and capped_rise; the run requires a `mult` count above zero); the halves end near {ra[-1]['target']} and {rb2[-1]['target']}",
            batches=CFG["e_stamp_blocks"] + -(-CFG["e_stamp_blocks"] // batch) + -(-len(w) // batch), seconds=sec,
            t0_blocks_before_cap_binds=fa, t0_mult_bound_blocks=ma)
        d_from = max(ra[-1]["target"], rb2[-1]["target"])
    d_blocks = 2
    d_target = cap_bound(d_from, permille or 1000, 2)
    leg("D", d_blocks + 2, (d_blocks + 2) * d_target, 0,
        f"median-plus-one and limit (margin 5 s), beside the forge's refused stamp-at-median and stamp-over-limit, at the target the leg before "
        f"leaves (about {d_from}); every node probed for its median, limit, stamp and clock offset", batches=5 + 2)
    a_mined = len(FORGE_KINDS) + 2 + 1      # each forged kind once, wrong-tag and other-chain-id twice, and the honest control
    a_blocks = 1 + CFG["final_blocks"]
    leg("A", a_blocks, (a_mined + CFG["final_blocks"]) * d_target, 0,
        f"{len(FORGE_KINDS)} forged blocks (each mined once, wrong-tag and other-chain-id twice) and the honest control, {CFG['a_forge_call_s']} s a forge call (measured, "
        f"run 3, at a target of 4) and the hashing at the target leg D leaves (about {d_target}); last, since the control is stamped at the clock; then the final blocks",
        batches=len(FORGE_KINDS) + 2, seconds=(a_mined + CFG["final_blocks"]) * d_target / hr + (len(FORGE_KINDS) + 1) * CFG["a_forge_call_s"] + a_blocks * per_block + 2 * per_batch)
    room = stamp_room_blocks(genesis_stamp, now, ftl, CFG["target_time_s"])
    for x in legs:
        x["stamp_room_60s_blocks_at_plan"] = room
    return legs


HASHRATE_DEFAULT_SOURCE = "the default: the MEASURED figure of the owed runs 2 and 3 (2026-12-11), not this machine's measurement now"


def slow_legs(legs: list[dict], total_minutes: float) -> list[str]:
    """PURE. The legs that cost the run's time (F5), largest first, each with its share and why (from its own figures): any leg of a tenth of the total or more."""
    why = {"E-stay": lambda x: (f"the 700-block stay at a binding cap carries the target from {x['binding']['700']['start_target']} to about "
                                f"{x['binding']['700']['end_target']} ({x['binding']['700']['hashes']} hashes; past the multiplicative threshold the cap compounds a block), "
                                f"and the warm-down back to E (i)'s band mines from that target ({x.get('warm_down_hashes')} hashes): a block costs about its target"
                                if "binding" in x and "700" in x["binding"] else "the stays and the warm-down after them"),
           "C": lambda x: (f"{x['blocks']:,} blocks (halves of {x['halves'][0]:,} and {x['halves'][1]:,} at once, after a warm-up of {x['warm_blocks']:,}) and the "
                           "stuck reports and five repairs after them" if "halves" in x else f"{x['blocks']:,} blocks and the repairs after them"),
           "E-reorg": lambda x: (f"{x['blocks']:,} blocks: reorgs of {' and '.join(str(d) for d in x['depths'])} (the deepest MAX_REWIND_DEPTH - {CFG['e_depth_below_cap']}), "
                                 f"each two halves at once (the loser d blocks, the winner d + {x['winner_extra']} in leg C's higher band), after their warm-ups"
                                 if "depths" in x else f"{x['blocks']:,} blocks"),
           "E-stamps": lambda x: "120 blocks in E (i)'s band of 200 to 400, half A block by block"}
    out = []
    for x in sorted(legs, key=lambda y: -y["minutes"]):
        if total_minutes and x["minutes"] >= total_minutes / 10:
            out.append(f"{x['leg']}: {x['minutes']} min ({round(100 * x['minutes'] / total_minutes)} %): {why.get(x['leg'], lambda y: 'its hashing and batches')(x)}")
    return out


def plan(hashrate: float | None = None, consts: dict | None = None, manifest: dict | None = None, genesis_stamp: int | None = None, now: int | None = None,
         hashrate_source: str = HASHRATE_DEFAULT_SOURCE, lwma_ratio: int | None = None, legs_asked: list[str] | None = None) -> dict:
    """PURE but for its defaults (read from files, never a process): the processes, ports, memory, hashrate and every leg's arithmetic. The plan's node figures are the
    LocalNet genesis manifest's (MAX_BRANCH_LEN stands for MAX_REWIND_DEPTH, which it equals by definition, `agc_state/mod.rs`); `consts` (the node's
    `--print-constants`) replaces them when the run has read them. Without a cap the plan holds legs A to D and leg E `not run` (never a refusal)."""
    if manifest is None:
        manifest = manifest_constants(MANIFEST.read_text()) if MANIFEST.exists() else {}
    if lwma_ratio is None:
        lwma_ratio = lwma_ratio_from_source(LWMA_SOURCE.read_text()) if LWMA_SOURCE.exists() else None
    consts = consts or {}
    rewind = consts.get("MAX_REWIND_DEPTH") or manifest.get("MAX_BRANCH_LEN")
    root = consts.get("ROOT_WINDOW_LEN") or manifest.get("ROOT_WINDOW_LEN")
    permille = manifest.get("AGC_DIFFICULTY_RISE_CAP_PERMILLE")
    ftl = manifest.get("future_time_limit")
    k = plan_figures(manifest, lwma_ratio)
    if genesis_stamp is None:
        genesis_stamp = genesis_stamp_from_source(GENESIS_SOURCE.read_text()) if GENESIS_SOURCE.exists() else None
    now = int(time.time()) if now is None else now
    hr = float(hashrate if hashrate is not None else CFG["hashrate_default_hs"])
    ready = bool(genesis_stamp and rewind and root and ftl)
    legs = leg_arithmetic(hr, permille, rewind, root, genesis_stamp, now, ftl, k) if ready else []
    asked = list(legs_asked or TIER_OF)
    legs = [x for x in legs if leg_asked(x["leg"], asked)]      # a --legs subset is priced and budgeted as itself (each leg is priced from the one before it in the full order)
    total_min = round(sum(x["minutes"] for x in legs), 1)
    notes = [NOT_RUN_NO_CAP] if not permille else []
    e_stamps = next((x for x in legs if x["leg"] == "E-stamps"), {})
    return {"leg": LEG, "story": "19.17b", "slow_legs": slow_legs(legs, total_min), "pricing": PRICING, "processes": PROCESSES, "ports": PORTS, "memory_mb": CFG["memory_mb"] + CFG["miner_light_mb"] * CFG["concurrent_miners"],
            "hashrate_hs": hr, "hashrate_source": hashrate_source, "cap_permille": permille, "cap_source": f"{MANIFEST.relative_to(REPO)} (Story 19.3's genesis input)",
            "mult_threshold": mult_threshold(permille) if permille and permille > 1000 else None,
            "t0_e_stamps_blocks_before_cap_binds": e_stamps.get("t0_blocks_before_cap_binds"), "t0_e_stamps_mult_bound_blocks": e_stamps.get("t0_mult_bound_blocks"),
            "genesis_stamp": genesis_stamp, "future_time_limit": ftl, "lwma_figures": k, "notes": notes,
            "constants": {"MAX_REWIND_DEPTH": rewind, "ROOT_WINDOW_LEN": root,
                          "source": "agc_node --print-constants" if consts.get("MAX_REWIND_DEPTH") else "the genesis manifest (MAX_BRANCH_LEN = MAX_REWIND_DEPTH); the run reads --print-constants"},
            "order": [x for x in LEG_ORDER if leg_asked(x, asked)], "legs_asked": asked, "tier": dict(TIER_OF), "legs": legs, "total_minutes": total_min, "budget_hours": CFG["budget_hours"], "command": COMMAND, "up_environment": UP_ENV,
            "results_dir": "testnet/results/story-19-17/", "result": RESULT_FILE, "estimate": "[ESTIMATE] every figure until the run measures it", "scope": SCOPE}


def plan_problems(p: dict, allow_long: bool = False) -> list[str]:
    """PURE. What is wrong with a plan: a cap read that is not above 1, no genesis stamp, a stamp schedule that runs past the clock, a total over the budget (unless
    `allow_long`), the memory, the ports, the majority, a missing field, or an armed environment that is not the profile. A MISSING cap is not a problem: leg E is
    `not run` (the plan's `notes` say so) and legs A to D run."""
    bad = []
    if p.get("cap_permille") is not None and p["cap_permille"] <= 1000:
        bad.append(f"the rise cap read is {p['cap_permille']} permille: not a cap above 1")
    if not p.get("genesis_stamp"):
        bad.append("no LocalNet genesis stamp read")
    if not p.get("future_time_limit") or not p["constants"].get("MAX_REWIND_DEPTH") or not p["constants"].get("ROOT_WINDOW_LEN"):
        bad.append("a node figure the plan needs (future_time_limit, MAX_BRANCH_LEN, ROOT_WINDOW_LEN) is missing from the genesis manifest")
    used = sum(x["stamp_seconds"] for x in p.get("legs", []))
    room = (p["legs"][0]["stamp_room_60s_blocks_at_plan"] * CFG["target_time_s"]) if p.get("legs") else 0
    if p.get("legs") and used > room:
        bad.append(f"the stamp schedule uses {used} s of back-dated stamps, the room from the genesis to the clock is {room} s")
    if p.get("legs") and p["total_minutes"] > p["budget_hours"] * 60 and not allow_long:
        bad.append(f"the plan's estimate is {p['total_minutes']} minutes, over the budget of {p['budget_hours']} h (pass --allow-long to run it anyway) [ESTIMATE]")
    if len(p["ports"]) != len(set(p["ports"])):
        bad.append("a port is used twice")
    if CFG["nodes"] != 10 or CFG["e_majority"] * 2 <= CFG["nodes"] or CFG["e_majority"] >= CFG["nodes"]:
        bad.append("the legs are a TEN-node drill with a majority of six and at least one honest node")
    if p["memory_mb"] > 9000:
        bad.append(f"{p['memory_mb']} MB is more than the machine can give")
    if p.get("up_environment", {}).get("AGC_LOCALNET_FREE_DIFFICULTY") != "1" or FEATURES not in p.get("up_environment", {}).get("AGC_CARGO_FLAGS", ""):
        bad.append("the network is not armed with the free-difficulty profile (G-profile: every node or none)")
    for k in ("processes", "ports", "memory_mb", "command", "legs", "result", "order"):
        if not p.get(k):
            bad.append(f"no {k}")
    return bad


def print_plan(p: dict, as_json: bool) -> None:
    if as_json:
        print(json.dumps({"plan": p, "cfg": {k: list(v) if isinstance(v, tuple) else v for k, v in CFG.items()}, "note": FOREIGN_NOTE}, indent=1))
        return
    print(f"{p['leg']} (Story {p['story']}): {p['processes']}\n  ports {p['ports'][0]}..{p['ports'][-1]} ({len(p['ports'])})  memory ~{p['memory_mb']} MB "
          f"(ten nodes and monerod {CFG['memory_mb']} MB, {CFG['concurrent_miners']} light miners)\n  hashrate {p['hashrate_hs']} H/s ({p['hashrate_source']}); rise cap "
          f"{p['cap_permille']} permille from {p['cap_source']} (the multiplicative regime from a target of {p['mult_threshold']}); genesis stamp {p['genesis_stamp']}; "
          f"{p['constants']}")
    for n in p.get("notes", []):
        print(f"  NOTE: {n}")
    print(f"  order: {' -> '.join(p['order'])}")
    for x in p["legs"]:
        print(f"  leg {x['leg']}: {x['blocks']} blocks, ~{x['hashes']} hashes, ~{x['minutes']} min, {x['stamp_seconds']} stamp-seconds: {x['note']}")
    if p.get("t0_e_stamps_blocks_before_cap_binds") is not None or p.get("cap_permille"):
        fb = p.get("t0_e_stamps_blocks_before_cap_binds")
        print(f"  T0 (Story 19.3's deferred item) [ESTIMATE]: leg E (i)'s median-plus-one half mines {None if fb is None else fb - 1} block(s) before the cap is expected "
              f"to bind multiplicatively (it binds from its block {fb}), and {p.get('t0_e_stamps_mult_bound_blocks')} of its {CFG['e_stamp_blocks']} blocks at that bound "
              "(the LWMA mirror of lwma_diff.rs and capped_rise, from the warm-down's window; the run counts them and requires a count above zero)")
    if p["legs"]:
        print(f"  stamp room at plan time: {p['legs'][0]['stamp_room_60s_blocks_at_plan']} blocks at 60 s from the genesis to the clock plus the limit")
    print(f"  total ~{p['total_minutes']} min (~{round(p['total_minutes'] / 60, 1)} h) against a budget of {p['budget_hours']} h  {p['estimate']}")
    print(f"  pricing: {p.get('pricing')}")
    for x in p.get("slow_legs") or []:
        print(f"  SLOW: {x}")
    print(f"  command: {p['command']}\n  result: {p['results_dir']}{p['result']}\n  {FOREIGN_NOTE}\n  {p['scope']}")


# ---------------------------------------------------------------------------------------------------------------------------------------------
# pure: the judges (each reads what the nodes themselves answered)
# ---------------------------------------------------------------------------------------------------------------------------------------------
def combine(parts: list[dict]) -> dict:
    """PURE. Several verdicts as one: RED when any is red, INVALID when any is not green (invalid, not run, missing), GREEN only when every one is; the reasons of
    the parts that decided it."""
    reds = [r for x in parts if x.get("verdict") == "red" for r in (x.get("reasons") or ["red"])]
    if reds:
        return {"verdict": "red", "reasons": reds}
    other = [r for x in parts if x.get("verdict") != "green" for r in (x.get("reasons") or [f"{x.get('verdict')}"])]
    if other or not parts:
        return {"verdict": "invalid", "reasons": other or ["nothing was judged"]}
    return {"verdict": "green", "reasons": []}


def fold_samples(rec: dict, samples: list[dict]) -> dict:
    """PURE. A leg's verdict with its sampler's agreement folded in: any sample that is not green (one node's differing next-height answer, a silent node, a control
    that did not answer) makes the leg RED, naming the sample; otherwise the leg's own verdict stands. Returns a new dict."""
    bad = [s for s in samples if s.get("verdict") != "green"]
    out = dict(rec)
    if bad:
        out["verdict"] = "red"
        out["reasons"] = list(rec.get("reasons") or []) + [f"sample {s.get('label', '?')}: {r}" for s in bad for r in (s.get("reasons") or [str(s.get("verdict"))])]
    out["samples_judged"] = len(samples)
    return out


def refusal_verdict(lines: list[dict], n: int, tips_before: dict, tips_after: dict, forge_error: str | None = None) -> dict:
    """PURE. One forged kind against `n` nodes (numbered 0..n-1). `lines` are the forge's per-node lines (`accepted` true/false/null, `reason`, `node`). GREEN: n
    DISTINCT nodes answered, every one a refusal with a non-empty reason, and every node's tip hash read before and after and the same. RED: a node accepted, a
    refusal with no reason, or a tip moved. INVALID: fewer than n distinct nodes answered (a null verdict or a missing line; a node answering twice counts once), or a
    node's tip was not read before or after (it cannot be judged unchanged). A reason that differs between nodes is a FINDING (the same bytes, the same rule),
    recorded, not a red. `forge_error` (the forge's stderr) is named in an INVALID verdict where no node answered: the forge's own refusal before it submitted
    (run 3's `replayed-monero-work`: 0 answers and no reason kept)."""
    why, findings = [], []
    answered = [l for l in lines if l.get("accepted") is not None]
    accepted = sorted({l.get("node") for l in answered if l.get("accepted") is True}, key=str)
    if accepted:
        why.append(f"accepted by {accepted}")
    empty = sorted({l.get("node") for l in answered if l.get("accepted") is False and not str(l.get("reason") or "").strip()}, key=str)
    if empty:
        why.append(f"refused with no reason by {empty}")
    unread = [i for i in range(n) if not (tips_before.get(i) or {}).get("hash") or not (tips_after.get(i) or {}).get("hash")]
    moved = [i for i in range(n) if i not in unread and tips_after[i]["hash"] != tips_before[i]["hash"]]
    if moved:
        why.append(f"the tip moved on nodes {moved}")
    reasons = {str(l.get("reason")) for l in answered if l.get("accepted") is False}
    if len(reasons) > 1:
        findings.append(f"{len(reasons)} different refusal reasons for the same bytes: " + " | ".join(sorted(r[:120] for r in reasons)))
    if why:
        return {"verdict": "red", "reasons": why, "findings": findings}
    distinct = {l.get("node") for l in answered} & set(range(n))
    inval = []
    if len(distinct) < n:
        inval.append(f"{len(distinct)} of {n} distinct nodes answered")
        inval += [str(l.get("error")) for l in lines if l.get("accepted") is None][:3]
        if not answered and forge_error:
            inval.append(f"the forge: {forge_error.strip()[-400:]}")
    if unread:
        inval.append(f"the tip of nodes {unread} was not read before and after, so they cannot be judged unchanged")
    if inval:
        return {"verdict": "invalid", "reasons": inval, "findings": findings}
    return {"verdict": "green", "reasons": [], "findings": findings}


def leg_a_verdict(kinds: dict[str, dict], control: dict | None, precondition_ok: bool) -> dict:
    """PURE. Leg A: INVALID when the precondition (a target of 4 or more) failed, the control was refused or missing, or any kind is invalid; RED when any kind is red;
    else GREEN."""
    if not precondition_ok:
        return {"verdict": "invalid", "reasons": ["the precondition failed: the target is below the leg's minimum, so below-target cannot be built"]}
    if not control or control.get("accepted") is not True:
        return {"verdict": "invalid", "reasons": [f"the honest control was not accepted: {(control or {}).get('reason') or (control or {}).get('error') or 'no answer'}"]}
    reds = [f"{k}: {'; '.join(v['reasons'])}" for k, v in kinds.items() if v["verdict"] == "red"]
    if reds:
        return {"verdict": "red", "reasons": reds}
    inval = [f"{k}: {'; '.join(v['reasons'])}" for k, v in kinds.items() if v["verdict"] != "green"]
    missing = [k for k in FORGE_KINDS if k not in kinds]
    if inval or missing:
        return {"verdict": "invalid", "reasons": inval + [f"{k}: not submitted" for k in missing]}
    return {"verdict": "green", "reasons": []}


def branch_work(blocks: list[dict], measure: str) -> int:
    """PURE. A branch's work by `measure`: `target` (the node's: the sum of `target_difficulty` over the branch's records) or `achieved` (the solver's hashes' difficulty).
    A block that does not name the measure is a ValueError (never counted as zero)."""
    if measure not in ("target", "achieved"):
        raise ValueError(f"unknown work measure {measure!r}")
    missing = [b.get("height") for b in blocks if b.get(measure) is None]
    if missing:
        raise ValueError(f"blocks at heights {missing} name no {measure}")
    return sum(int(b[measure]) for b in blocks)


def withheld_winner(withheld: list[dict], honest: list[dict], measure: str = "target") -> str:
    """PURE. Leg B's prediction: `withheld` if its branch's work above the fork is greater, `honest` if less, `tie` if equal (each node keeps what it saw first)."""
    w, h = branch_work(withheld, measure), branch_work(honest, measure)
    return "withheld" if w > h else ("honest" if h > w else "tie")


def leg_b_verdict(predicted: str, on: dict[int, str | None], withheld_tip: str | None, honest_tip: str, isolated: int, stuck: list[int], n: int | None = None) -> dict:
    """PURE. One k of leg B. `on` is each node's tip hash after the heal (before a tie is resolved). GREEN: all `n` nodes answered, every one on the predicted winner
    (for a tie, the isolated node on the withheld tip and the others on the honest one), no node `stuck`. INVALID: fewer than `n` nodes answered (and nothing red)."""
    why = []
    if stuck:
        why.append(f"nodes {stuck} report stuck")
    for i, h in sorted(on.items()):
        if h is None:
            continue
        if predicted == "withheld":
            want = withheld_tip
        elif predicted == "honest":
            want = honest_tip
        else:
            want = withheld_tip if i == isolated else honest_tip
        if h != want:
            why.append(f"node {i} is on {str(h)[:10]}, the prediction ({predicted}) puts it on {str(want)[:10]}")
    if why:
        return {"verdict": "red", "reasons": why}
    n = len(on) if n is None else n
    got = sorted(i for i, h in on.items() if h is not None)
    if len(set(got) & set(range(n))) < n or n == 0:
        return {"verdict": "invalid", "reasons": [f"{len(got)} of {n} nodes answered with a tip"]}
    return {"verdict": "green", "reasons": []}


def reorg_record_verdict(expected: dict[int, int], others: list[int], reorgs: dict[int, list[int] | None], fork_height: int) -> dict:
    """PURE. The nodes' own record of a switch: `expected` names each node that must have reorganised from `fork_height` and the depth it lost (its old tip's height
    above the fork); `others` must record NO reorg from that height. `reorgs` is each node's list of fork heights from its log (`reorg_forks`), None when the log was
    not read. RED: an expected node with no such reorg, or another node with one. INVALID: a log not read. The depths are recorded."""
    why, unread = [], []
    for i in sorted(set(expected) | set(others)):
        got = reorgs.get(i)
        if got is None:
            unread.append(i)
            continue
        if i in expected and fork_height not in got:
            why.append(f"node {i} recorded no reorg from height {fork_height} (depth {expected[i]} expected; its log names {got[-5:]})")
        if i in others and fork_height in got:
            why.append(f"node {i} recorded a reorg from height {fork_height}, which no prediction gives it")
    if why:
        return {"verdict": "red", "reasons": why, "depths": {str(i): d for i, d in expected.items()}}
    if unread:
        return {"verdict": "invalid", "reasons": [f"the logs of nodes {unread} were not read"], "depths": {str(i): d for i, d in expected.items()}}
    return {"verdict": "green", "reasons": [], "depths": {str(i): d for i, d in expected.items()}}


def tip_switches(log_text: str) -> list[tuple[int, str]]:
    """PURE. The (height, hash) of each tip a node's log says it reached by a reorg (`AGC_BLOCK_TIP ... source=reorg`, written as the switch is applied)."""
    return [(int(h), x) for h, x in re.findall(r"AGC_BLOCK_TIP height=(\d+) hash=([0-9a-f]{64}) [^\n]*source=reorg\b", log_text)]


def with_witnessed_switch(reorgs: dict[int, list[int] | None], switches: dict[int, list[tuple[int, str]] | None], fork_height: int, winner: tuple[int, str],
                          loser_tip: tuple[int, str], cut: dict[int, tuple[int, str] | None]) -> dict[int, list[int] | None]:
    """PURE. DW-2362: `applied N block(s) in a reorg from height H` is the line of a sync that ENDED well, and a peer that hangs up right after a long reorg cost the
    node that line, not the reorg. So the fork is also read from the switch itself, only when all of it holds: the node was seen on the losing tip at the cut
    (`cut`), above the fork, and its log since then holds EXACTLY ONE switch, to the winning tip by height and hash. A node with a switch and no such history keeps
    the list its log gave; one whose log was not read stays None. The judge (`reorg_record_verdict`) is unchanged: a winner with a switch to this tip is still red."""
    out: dict[int, list[int] | None] = {}
    for i, forks in reorgs.items():
        seen = switches.get(i)
        if forks is None or seen is None:
            out[i] = None
        elif fork_height not in forks and list(seen) == [winner] and (cut.get(i) == loser_tip or cut.get(i) == winner) and loser_tip[0] > fork_height:
            out[i] = [*forks, fork_height]
        else:
            out[i] = list(forks)
    return out


def leg_b_reorgs_expected(predicted: str, k: int, isolated: int, nodes: list[int]) -> tuple[dict[int, int], list[int]]:
    """PURE. Leg B's reorgs from the fork, by the prediction, after the deciding block: the withheld branch wins, so each of the nine loses its one honest block
    (depth 1); or the honest branch wins (or ties and the next honest block decides), so the isolated node loses its k blocks (depth k). The control (k = 0) loses
    nothing: no node may record a reorg from the fork."""
    if k == 0:
        return {}, list(nodes)
    if predicted == "withheld":
        return {i: 1 for i in nodes if i != isolated}, [isolated]
    return {isolated: k}, [i for i in nodes if i != isolated]


def stuck_verdict(loser_health: dict[int, str | None], winners_moved: list[int], repaired: dict[int, bool]) -> dict:
    """PURE. Leg C: GREEN when every losing node reported `stuck:` (Story 18.13), every one was repaired to the tip and no winner left the winning chain. A SILENT loser (it
    reported a health that is not stuck) is RED: that is the finding the leg exists to show or rule out. INVALID: no loser was read at all, or a loser's health was
    not read (None), and nothing is red."""
    if not loser_health:
        return {"verdict": "invalid", "reasons": ["no losing node's health was read"]}
    why = []
    silent = sorted(i for i, h in loser_health.items() if h is not None and not str(h).startswith("stuck:"))
    if silent:
        why.append(f"losing nodes {silent} never reported `stuck:` (silent losers)")
    if winners_moved:
        why.append(f"winning nodes {winners_moved} left the winning chain")
    unrepaired = sorted(i for i in loser_health if not repaired.get(i))
    if unrepaired:
        why.append(f"losing nodes {unrepaired} did not reach the tip")
    if why:
        return {"verdict": "red", "reasons": why}
    unread = sorted(i for i, h in loser_health.items() if h is None)
    if unread:
        return {"verdict": "invalid", "reasons": [f"the health of losing nodes {unread} was not read"]}
    return {"verdict": "green", "reasons": []}


def leg_c_readings(past_cap: dict, half_a: list[int]) -> tuple[dict[int, str | None], dict[int, bool]]:
    """PURE. Leg C's readings from `agc_attack.past_cap_recovery`'s record (`res["past_cap"]`): each loser's health (`stuck[str(i)]["health"]` when it reported stuck,
    else `health_at_end[str(i)]`) and whether its recovery reached the tip (`recovery[str(i)]["reached_tip"]`, set by both `recover_node` and `timed_resync`)."""
    stuck, end, recovery = past_cap.get("stuck") or {}, past_cap.get("health_at_end") or {}, past_cap.get("recovery") or {}
    health = {i: (stuck.get(str(i)) or {}).get("health") or end.get(str(i)) for i in half_a}
    repaired = {i: bool((recovery.get(str(i)) or {}).get("reached_tip")) for i in half_a}
    return health, repaired


def stamp_pair_verdict(plus_one: dict[int, bool | None], at_median: dict[int, bool | None], limit: dict[int, bool | None], over_limit: dict[int, bool | None],
                       n: int) -> dict:
    """PURE. Leg D, read together: an accepted `median + 1` beside a refused `median`, an accepted `limit - 5` beside a refused `limit + 5`, on every one of `n` nodes.
    Each dict is node -> accepted (True) / refused (False) / no verdict (None). RED: a node on the wrong side. INVALID: fewer than `n` nodes gave a verdict (as
    `refusal_verdict`)."""
    why, short = [], []
    for name, d, want in (("median-plus-one", plus_one, True), ("stamp-at-median", at_median, False), ("limit", limit, True), ("stamp-over-limit", over_limit, False)):
        bad = sorted(i for i, v in d.items() if v is not None and v is not want)
        if bad:
            why.append(f"{name}: nodes {bad} {'refused' if want else 'accepted'} it")
        got = {i for i, v in d.items() if v is not None} & set(range(n))
        if len(got) < n:
            short.append(f"{name}: {len(got)} of {n} nodes gave a verdict")
    if why:
        return {"verdict": "red", "reasons": why}
    if short:
        return {"verdict": "invalid", "reasons": short}
    return {"verdict": "green", "reasons": []}


def tip_acceptance(tips: dict[int, dict | None], row: dict) -> dict[int, bool | None]:
    """PURE. Leg D's reading of who took a block from each node's tip after the wait: on the block, True; at or above its height on another block, False (it chose
    something else: a refusal); below its height or no answer, None (it may only lag: no verdict, which `stamp_pair_verdict` makes INVALID, never red)."""
    out: dict[int, bool | None] = {}
    for i, v in tips.items():
        if not v or v.get("hash") is None:
            out[i] = None
        elif v["hash"] == row["hash"]:
            out[i] = True
        elif v.get("height") is not None and row.get("height") is not None and int(v["height"]) >= int(row["height"]):
            out[i] = False
        else:
            out[i] = None
    return out


def clock_offsets(probes: dict[int, dict | None], t_before: float, t_after: float) -> dict[str, dict]:
    """PURE. Each node's clock against the driver's, as far as its probe shows it: the template stamp is max(the node's clock, median + 1), so where it is above
    median + 1 it IS the node's clock, read between `t_before` and `t_after`; the offset is that stamp minus their midpoint (resolution: a second plus the probe's
    span). Where the stamp is median + 1 the clock is not visible: said, not guessed."""
    out = {}
    mid = (t_before + t_after) / 2
    for i, p in sorted(probes.items()):
        if not p or p.get("template_stamp") is None:
            out[str(i)] = {"offset_s": None, "how": "no probe answer"}
            continue
        med = p.get("median_stamp")
        rec = {"template_stamp": p["template_stamp"], "median_stamp": med, "limit": None if p.get("future_time_limit") is None else
               round(mid) + int(p["future_time_limit"]), "future_time_limit": p.get("future_time_limit")}
        if med is not None and p["template_stamp"] > med + 1:
            rec.update(offset_s=round(p["template_stamp"] - mid, 1), how=f"the template stamp is the node's clock; resolution about {round(t_after - t_before + 1, 1)} s")
        else:
            rec.update(offset_s=None, how="the template stamp is median + 1, so the node's clock is not visible in its probe: not measured")
        out[str(i)] = rec
    return out


def one_target_verdict(answers: dict[int, dict | None], control: dict | None = None, require_control: bool = False) -> dict:
    """PURE. The sampler's judge: every node answered, every answer names one next height, one tip and one target; and, when a control's answer is given, the same as
    the control's. RED names each differing node; a control that was named (`require_control`) but gave no answer is RED, never a silent fall back to another node."""
    why = []
    if require_control and not control:
        why.append("the control node gave no answer")
    silent = sorted(i for i, a in answers.items() if not a)
    if silent:
        why.append(f"nodes {silent} gave no answer")
    got = {i: a for i, a in answers.items() if a}
    if not got:
        return {"verdict": "red", "reasons": why or ["no answer"]}
    ref = control or got[min(got)]
    key = ("height", "tip_hash", "target_difficulty")
    for i, a in sorted(got.items()):
        diff = [k for k in key if a.get(k) != ref.get(k)]
        if diff:
            why.append(f"node {i} answers " + ", ".join(f"{k}={a.get(k)!s:.12}" for k in diff) + (" against the control's " if control else " against ")
                       + ", ".join(f"{ref.get(k)!s:.12}" for k in diff))
    return {"verdict": "red" if why else "green", "reasons": why, "height": ref.get("height"), "target": ref.get("target_difficulty")}


def rise_cap_verdict(series: list[tuple[int, int]], cap_permille: int) -> dict:
    """PURE. Leg E (iv): `series` is (height, target) on ONE chain, ascending. Between two samples `d` heights apart the target may rise at most to `cap_bound(p, cap, d)`;
    a drop is allowed (the cap bounds a rise) but never to a target below 1. RED names the first step over the bound. The largest step ratio is reported."""
    why, worst = [], 0.0
    pts = sorted(series)
    if not pts:
        return {"verdict": "red", "reasons": ["no sample"], "max_ratio": None, "steps": 0}
    for (h, t) in pts:
        if t < 1:
            why.append(f"height {h}: a target of {t}, below 1")
    for (h0, t0), (h1, t1) in zip(pts, pts[1:]):
        if h1 <= h0 or t0 < 1 or t1 < 1:
            continue
        worst = max(worst, t1 / t0)
        bound = cap_bound(t0, cap_permille, h1 - h0)
        if t1 > bound:
            why.append(f"heights {h0}->{h1}: {t0} -> {t1} (x{t1 / t0:.4f}), over the cap's bound {bound} at {cap_permille} permille")
    return {"verdict": "red" if why else "green", "reasons": why, "max_ratio": round(worst, 6), "steps": len(pts) - 1}


def cap_bound_counts(series: list[tuple[int, int]], cap_permille: int) -> dict[str, int]:
    """PURE. The consecutive-height steps of `series` that sit EXACTLY at the cap's bound, counted apart: `mult` where the parent is in the multiplicative regime
    (floor(p * cap / 1000) > p + 1, so the bound is the cap's own figure), `floor` where the bound is the +1 floor (a natural LWMA step reaches p + 1 too, so these
    are no evidence that the multiplicative cap bound). Evidence for DW-1912 is `mult` above zero."""
    pts = sorted(series)
    out = {"mult": 0, "floor": 0}
    for (h0, t0), (h1, t1) in zip(pts, pts[1:]):
        if h1 == h0 + 1 and t0 >= 1 and t1 == cap_bound(t0, cap_permille):
            out["mult" if mult_regime(t0, cap_permille) else "floor"] += 1
    return out


def stay_verdict(series: list[tuple[int, int]], cap_permille: int, start_target: int, blocks: int) -> dict:
    """PURE. One stay of leg E (iv): `rise_cap_verdict`, the two counts, and the gate: a stay that could reach the multiplicative regime (`stay_needs_mult`) with no
    step at the multiplicative bound is INVALID, "not evidence for DW-1912"; a stay that cannot (the 100 stay from a small target) is judged by the rise alone and its
    record says it sits in the +1 floor regime."""
    v = rise_cap_verdict(series, cap_permille)
    counts = cap_bound_counts(series, cap_permille)
    gated = stay_needs_mult(start_target, blocks, cap_permille)
    v.update(cap_bound_mult=counts["mult"], cap_bound_floor=counts["floor"], gated_on_mult=gated)
    if gated:
        if v["verdict"] == "green" and counts["mult"] == 0:
            v["verdict"], v["reasons"] = "invalid", ["the cap never bound in the multiplicative regime in this stay: not evidence for DW-1912"]
    else:
        v["regime_note"] = (f"from a target of {start_target}, {blocks} blocks stay below {mult_threshold(cap_permille)} even with the cap binding at every block: the "
                            "+1 floor regime, where a step at the bound is no evidence that the multiplicative cap bound; judged by the rise alone")
    return v


def honest_control_verdict(series: list[tuple[int, int]], cap_permille: int) -> dict:
    """PURE. Leg E (iv)'s honest control (all ten at spacing:60, no stay): no step over the cap AND no step at the multiplicative bound (`mult` == 0): an honest
    schedule never drives the target to the cap. RED otherwise. The +1 floor count is recorded (a natural step there is not a binding)."""
    v = rise_cap_verdict(series, cap_permille)
    counts = cap_bound_counts(series, cap_permille)
    v.update(cap_bound_mult=counts["mult"], cap_bound_floor=counts["floor"])
    if counts["mult"]:
        v["verdict"] = "red"
        v["reasons"] = list(v["reasons"]) + [f"the honest control reached the multiplicative bound at {counts['mult']} step(s) (max ratio {v['max_ratio']})"]
    return v


def stamps_half_verdict(series: list[tuple[int, int]], cap_permille: int) -> dict:
    """PURE. Leg E (i)'s median-plus-one half: `rise_cap_verdict` and the counts; no step at the multiplicative bound is INVALID, "not evidence for DW-1912"
    (Story 19.3's deferred item: the two-stamp leg must cross a binding cap)."""
    v = rise_cap_verdict(series, cap_permille)
    counts = cap_bound_counts(series, cap_permille)
    v.update(cap_bound_mult=counts["mult"], cap_bound_floor=counts["floor"])
    if v["verdict"] == "green" and counts["mult"] == 0:
        v["verdict"], v["reasons"] = "invalid", ["the cap never bound in the multiplicative regime in the median-plus-one half: not evidence for DW-1912"]
    return v


def reorg_forks(log_text: str) -> list[int]:
    """PURE. The fork heights a node's own log names for each reorg it applied (`agc_peer_sync.rs`: `applied N block(s) in a reorg from height H`)."""
    return [int(x) for x in re.findall(r"applied \d+ block\(s\) in a reorg from height (\d+)", log_text)]


def overall(parts: dict[str, dict]) -> dict:
    """PURE. The run's verdict: GREEN only when every leg run is green; RED when any is red; else INVALID or NOT RUN, by name."""
    reds = [f"{k}: {'; '.join(v.get('reasons', [])[:3])}" for k, v in parts.items() if v.get("verdict") == "red"]
    if reds:
        return {"verdict": "red", "reasons": reds}
    other = [f"{k}: {v.get('verdict')}" + (f": {clip(v['reasons'][0])}" if v.get("reasons") else "") for k, v in parts.items() if v.get("verdict") != "green"]
    if other or not parts:
        return {"verdict": "invalid", "reasons": other or ["no leg ran"]}
    return {"verdict": "green", "reasons": []}


def clip(text: str, limit: int | None = None) -> str:
    """PURE. One line, at most `limit` (`reason_clip`) characters: newlines folded, the cut marked."""
    t = " ".join(str(text).split())
    n = CFG["reason_clip"] if limit is None else limit
    return t if len(t) <= n else t[:n - 3] + "..."


def verdict_line(name: str, rec: dict) -> str:
    """PURE. A leg's verdict line on stdout (F1): the verdict, the seconds and, when it is not green, its first reasons on the same line, clipped. Run 3 printed
    `leg C: invalid in 4143.5 s` and nothing else, and its result was never written: the reasons were lost."""
    out = f"leg {name}: {rec.get('verdict')}" + (f" in {rec['seconds']} s" if rec.get("seconds") is not None else "")
    reasons = [r for r in rec.get("reasons") or [] if str(r).strip()]
    if rec.get("verdict") != "green" and reasons:
        out += ": " + clip(" | ".join(str(r) for r in reasons[:3]))
    return out


RUNNING_REASON = "the leg was still running when this record was written (a run stopped or killed)"


def write_progress(path: Path, doc: dict) -> None:
    """The run's record so far, written ATOMICALLY (a temporary file in the same directory, then `os.replace`): a reader never sees half a file, and a run that is
    stopped or killed keeps every finished leg's record (F1)."""
    path.parent.mkdir(parents=True, exist_ok=True)
    tmp = path.with_name(f".{path.name}.{os.getpid()}.tmp")
    try:
        tmp.write_text(json.dumps(doc, indent=1, default=str) + "\n")
        os.replace(tmp, path)
    except BaseException:
        tmp.unlink(missing_ok=True)      # no half-written temporary file is left beside the record
        raise


def run_legs(order, wanted: list[str], legs: dict, parts: dict, say, write, begin=None, fold=None, after_failure=None, skip=None, clock=time.monotonic) -> str | None:
    """The leg loop, with its effects passed in (so a test drives it with fake legs): for each leg of `order` that is `wanted` (`leg_asked`), `begin(name)`, the leg, `fold`
    (its samples) and, on ANY exception, that leg's `invalid` with the exception named and `after_failure(rec)` (True while the network still reaches one tip; False
    makes every later leg `not run`, by name); `begin` runs inside the leg's try, so its failure is that leg's `invalid`. A leg that returns without a verdict
    is `invalid` ("the leg set no verdict"). Before a leg runs it is recorded `running` and written; after EVERY leg (run, failed, skipped or not run) its
    verdict line goes to `say` with its first reasons, and `write(name)` records the whole result so far. Returns the leg after which the network was unusable,
    or None."""
    unusable = None
    for name in order:
        if not leg_asked(name, wanted):
            continue
        rec: dict = {}
        parts[name] = rec
        why = f"the network no longer reached one tip after leg {unusable}" if unusable else (skip(name) if skip else None)
        if why:
            rec.update(verdict="not run", reasons=[why])
        else:
            t0 = clock()
            say(f"leg {name}")
            rec.update(verdict="running", reasons=[RUNNING_REASON])
            write(f"{name} (running)")      # a killed run names the leg it was in; the leg's own verdict replaces this
            try:
                if begin:
                    begin(name)      # inside the try: a start that fails (a ban not lifted) is THIS leg's invalid, by name
                legs[name](rec)
                if rec.get("verdict") in (None, "running"):
                    rec.update(verdict="invalid", reasons=["the leg set no verdict"])
                else:
                    rec["reasons"] = [r for r in rec.get("reasons") or [] if r != RUNNING_REASON]
                if fold:
                    rec.update(fold(rec))
            except Exception as e:  # noqa: BLE001. One leg's failure is that leg's record; the network is then checked before the next leg
                failed = {"verdict": "invalid", "reasons": [f"{type(e).__name__}: {e}"]}
                rec.update(fold(failed) if fold else failed)
                if after_failure and not after_failure(rec):
                    unusable = name
            rec["seconds"] = round(clock() - t0, 1)
        say(verdict_line(name, rec))
        write(name)
    return unusable


def allow_list_block(text: str) -> tuple[int, int] | None:
    """PURE. The (start, end) character span of the ONE `grpc_server_allow_methods = [` list of a config (to its first line that is `]`), or None when there is not
    exactly one such list or it is not closed."""
    starts = [m for m in re.finditer(r"^grpc_server_allow_methods = \[\n", text, re.M)]
    if len(starts) != 1:
        return None
    close = re.compile(r"^\]\s*$", re.M).search(text, starts[0].end())
    return (starts[0].start(), close.end()) if close else None


def with_block_range_allowed(text: str) -> tuple[str, bool]:
    """PURE. A node's config.toml with `get_agc_block_range` added to its `grpc_server_allow_methods` (F3): the forge's `replayed-monero-work` reads the previous
    block's bytes through that route (`agc_pow_forge.rs` `pow_data_at`; its stamp kinds read only `get_agc_header_range`, which the preset allows), and the MINING
    preset `up.sh` writes (`make_config` concatenates `c_base_node_b_mining_allow_methods.toml` with the other presets into each node's `localnet/config/config.toml`:
    one list) does not allow it, so in run 3 the forge was refused before it submitted anything (0 answers). `rewriter_leg.py` `allow_block_range`'s way. The
    "already allowed" test reads INSIDE the list only (an uncommented entry, with or without its trailing comma); a config without exactly one closed list is a
    ValueError naming it. (text, changed)."""
    span = allow_list_block(text)
    if span is None:
        n = len(re.findall(r"^grpc_server_allow_methods = \[\n", text, re.M))
        raise ValueError(f"the config has {n} grpc_server_allow_methods list(s), or one that is not closed: get_agc_block_range cannot be allowed")
    if re.search(r'^\s*"get_agc_block_range"\s*,?\s*$', text[span[0]:span[1]], re.M):
        return text, False
    head = text.index("\n", span[0]) + 1
    return text[:head] + '    "get_agc_block_range",\n' + text[head:], True


def over_limit_s_for(target: int, hashrate: float) -> int:
    """PURE. The forge's `--over-limit-s` for `stamp-over-limit`: the forge sets the stamp BEFORE it mines, and submits it only while it is still over the clock plus
    the limit; at a high target (leg D after E-stamps, about 400) the solve can outlast the default 5 s and the line comes back unsent (`accepted: null`, INVALID).
    The margin is the default, or the expected solve time times `mine_timeout_factor` plus the default, whichever is larger: the stamp is still over the limit, by
    more than 5 s, which the record says."""
    return max(CFG["over_limit_min_s"], int(target / max(hashrate, 1e-9) * CFG["mine_timeout_factor"]) + CFG["over_limit_min_s"])


# ---------------------------------------------------------------------------------------------------------------------------------------------
# the legs (OWED: nothing below has run). `L` is the agc_live module, passed in by cmd_pow_legs so this file imports none of it.
# ---------------------------------------------------------------------------------------------------------------------------------------------
class Ctx:
    """What the legs share: the network, the agc_live module, the cap, the constants, the series, the result and the samples of the running leg."""

    def __init__(self, a, net, res: dict, L, permille: int | None, consts: dict, threads: int, hashrate: float):
        self.a, self.net, self.res, self.L, self.permille, self.consts, self.threads, self.hashrate = a, net, res, L, permille, consts, threads, hashrate
        self.series: list[dict] = res.setdefault("series", [])
        self.leg_samples: list[dict] = []
        self.log_offsets: dict[int, int] = {}      # each node's file-log size when the running leg began (agc_live's LOG_MARKS stay the command's, for L4)
        self.over_limit_s: int | None = None        # the last `--over-limit-s` the forge was given (recorded by legs A and D)
        self.unban_pending: set[int] = set()        # nodes whose bans could not be lifted (unban_quietly); the next leg's start fails on them by name
        self.guard_stamps = False                   # F2: set by `run` for every leg before E-stamps; `check_stamp_room` then fails a leg whose median reached the clock
        self.lock = threading.Lock()

    def say(self, msg: str) -> None:
        self.L.say(f"[pow-legs] {msg}")

    @property
    def all(self) -> list[int]:
        return list(range(self.net.n))


def grpc_url(net, i: int) -> str:
    return f"http://127.0.0.1:{net.nodes[i]['grpc']}"


def forge_bin(L) -> Path:
    return L.BIN / "examples" / "agc_pow_forge"


def map_forge_nodes(lines: list[dict], url_to_node: dict[str, int]) -> list[dict]:
    """PURE. The forge names each node by the gRPC URL it was given; the judges key on the node's index. A URL the map does not hold is kept as it was (the judges then
    do not count it as one of the ten)."""
    for l in lines:
        l["node"] = url_to_node.get(l.get("node"), l.get("node"))
    return lines


def json_lines(text: str) -> list[dict]:
    out = []
    for ln in text.splitlines():
        if ln.startswith("{"):
            try:
                out.append(json.loads(ln))
            except ValueError:
                pass
    return out


def probe(c: Ctx, i: int) -> dict | None:
    """Node i's own answer for its next block (`agc_miner --probe`): height, target, tip, template stamp, the parents' stamps and median, the limit and the median count."""
    try:
        r = subprocess.run([str(c.L.MINER), "--grpc", grpc_url(c.net, i), "--network", "localnet", "--probe"], capture_output=True, text=True, timeout=CFG["probe_timeout_s"])
    except subprocess.TimeoutExpired:
        return None
    rows = json_lines(r.stdout)
    return rows[-1] if r.returncode == 0 and rows else None


def probe_need(c: Ctx, i: int, label: str, *keys: str) -> dict:
    """`probe`, or a Fail that names the node and the missing field: never a silent default."""
    p = probe(c, i)
    if not p:
        raise c.L.Fail(f"{label}: node {i} gave no probe answer")
    missing = [k for k in keys if p.get(k) is None]
    if missing:
        raise c.L.Fail(f"{label}: node {i}'s probe answer names no {', '.join(missing)}: {json.dumps(p)[:300]}")
    return p


def target_of(c: Ctx, i: int, label: str) -> int:
    return int(probe_need(c, i, label, "target_difficulty")["target_difficulty"])


def sample(c: Ctx, nodes: list[int], label: str, control: int | None = None) -> dict:
    """The sampler: every node of `nodes` probed at once; the series kept; `one_target_verdict` over the answers (and a control node's, when named: a named control
    that does not answer is red). Every sample is also the running leg's, folded into its verdict by `run`."""
    with cf.ThreadPoolExecutor(max_workers=max(1, len(nodes))) as ex:
        answers = dict(zip(nodes, ex.map(lambda i: probe(c, i), nodes)))
    ctrl = answers.get(control) if control is not None else None
    v = one_target_verdict(answers, ctrl, require_control=control is not None)
    with c.lock:
        for i, x in answers.items():
            if x:
                c.series.append({"label": label, "node": i, "height": x.get("height"), "target": x.get("target_difficulty"), "stamp": x.get("template_stamp"),
                                 "median": x.get("median_stamp"), "highest": max(x.get("parent_stamps") or [], default=None), "tip": x.get("tip_hash"), "ftl": x.get("future_time_limit")})
        s = {"label": label, "nodes": nodes, "control": control, **v}
        c.res.setdefault("samples", []).append(s)
        c.leg_samples.append(s)
    return v


def require_sample(c: Ctx, nodes: list[int], label: str, control: int | None = None) -> dict:
    v = sample(c, nodes, label, control)
    if v["verdict"] != "green":
        raise c.L.Fail(f"{label}: the nodes' next-height answers differ: {'; '.join(v['reasons'][:4])}")
    if c.guard_stamps:      # F2, after the batch: the highest parent stamp EVERY node named at this label
        rows = [x for x in c.series if x["label"] == label]
        if not rows:
            raise c.L.Fail(f"{label}: the stamp guard is on and the sample kept no row to read a stamp from")
        for x in rows:
            check_stamp_room(c, {"parent_stamps": [x["highest"]] if x.get("highest") is not None else []}, f"{label} (node {x['node']})")
    return v


def guard_on(name: str) -> bool:
    """PURE. Whether F2's stamp guard runs during leg `name`: every leg before E-stamps in `LEG_ORDER`; never E-stamps, D, A or the final blocks."""
    return name in LEG_ORDER[:LEG_ORDER.index("E-stamps")]


def check_stamp_room(c: Ctx, p: dict, label: str) -> None:
    """F2's guard: before E-stamps, a probe that names a parent stamped near the clock fails the leg AT ONCE (`stamp_room_lost`), naming it. A probe that names
    no parent stamp while the guard is on fails the leg too: the guard is never silently off."""
    if not c.guard_stamps:
        return
    if not p.get("parent_stamps"):
        raise c.L.Fail(f"{label}: the stamp guard is on and the answer names no parent_stamps: {json.dumps(p, default=str)[:300]}")
    why = stamp_room_lost(max(int(x) for x in p["parent_stamps"]), int(time.time()))
    if why:
        raise c.L.Fail(f"{label}: {why}")


def mine_batch(c: Ctx, node: int, blocks: int, mode: str) -> list[dict]:
    """Mine `blocks` on `node` with the solver (the target is the template's) and stamp `mode`, cut by `fit_batch` so a `spacing` batch never runs past the clock. Every
    row gets `target`: the node's own answer just before the batch for its first block, and None (said in `target_source`) for a later block of the same batch,
    whose target no answer names. The miner's time limit is the batch's expected hashing time (`block_timeout`), never less than agc_live's own."""
    rows: list[dict] = []
    while len(rows) < blocks:
        p = probe_need(c, node, f"mine on node {node}", "target_difficulty", "height", "future_time_limit", *(("median_stamp",) if c.guard_stamps else ()))
        check_stamp_room(c, p, f"mine on node {node}")      # F2: after the batch before this one (and before the first)
        parents = p.get("parent_stamps") or []
        last = parents[-1] if parents else p.get("template_stamp")
        if last is None:
            raise c.L.Fail(f"node {node}'s probe names no parent stamp and no template stamp: {json.dumps(p)[:300]}")
        med = p.get("median_stamp")
        m, n = fit_batch(mode, int(last), int(time.time()), int(p["future_time_limit"]), CFG["stamp_margin_s"], blocks - len(rows), None if med is None else int(med),
                         max((int(x) for x in parents), default=None))
        pause = CFG["limit_pause_ms"] if m.startswith("limit") else 0
        got = c.L.mine(c.net, node, n, pause_ms=pause, extra=["--difficulty", "2", "--threads", str(c.threads), "--stamp", m],
                       timeout=block_timeout(int(p["target_difficulty"]), n, c.permille, c.hashrate, pause / 1000))
        if not got:
            raise c.L.Fail(f"the miner returned no block (node {node}, {n} block(s) at {m})")
        for j, row in enumerate(got):
            if j == 0:
                row["target"], row["parent_height"], row["target_source"] = int(p["target_difficulty"]), int(p["height"]) - 1, "the node's probe just before the block"
            else:
                row["target"], row["target_source"] = None, "not read: a later block of one miner call (no node answer names it)"
        rows += got
    return rows


def mine_one_sampled(c: Ctx, node: int, mode: str) -> dict:
    """One block on `node`: its target is the node's own answer just before it (`--probe`, in `mine_batch`), its achieved difficulty the solver's.
    Where the mode asked does not fit, `fit_batch` picks another (the block's line names the mode it was mined with)."""
    return mine_batch(c, node, 1, mode)[-1]


def mine_steered(c: Ctx, node: int, total: int, mode_of, sample_nodes: list[int], label: str) -> list[dict]:
    """`total` blocks on `node` in batches; `mode_of(target)` picks the stamp mode from the node's current target (a fixed mode or leg C's controller); after each batch
    the `sample_nodes` reach one tip and are sampled."""
    rows: list[dict] = []
    while len(rows) < total:
        rows += mine_batch(c, node, min(CFG["batch"], total - len(rows)), mode_of(target_of(c, node, label)))
        c.L.require_single_tip(c.net, f"{label} at {rows[-1]['height']}", nodes=sample_nodes, timeout=CFG["settle_s"], want=rows[-1]["hash"])
        require_sample(c, sample_nodes, f"{label} @{rows[-1]['height']}")
    return rows


def warm_to(c: Ctx, band: tuple[int, int], label: str, spacings: tuple[int, int, int] | None = None, node: int = 0) -> dict:
    """Steer the shared chain's target into `band` with the controller (`spacing_for`, re-read every batch), all ten sampled after each batch. Returns the targets at
    the start and the end and the blocks mined."""
    start = target_of(c, node, label)
    mined = 0
    for _ in range(CFG["e_warm_max_batches"]):
        t = target_of(c, node, label)
        if band[0] <= t <= band[1]:
            return {"band": list(band), "from": start, "to": t, "blocks": mined}
        mined += len(mine_steered(c, node, CFG["batch"], lambda x: f"spacing:{spacing_for(x, band, spacings)}", c.all, label))
    raise c.L.Fail(f"{label}: the target did not reach the band {band} within {CFG['e_warm_max_batches']} batches (from {start})")


def first_warm_up(c: Ctx, rec: dict, name: str) -> int:
    """Leg B's warm-up, and leg A's when it runs alone: batches of `a_warmup_blocks` at `a_warmup_spacing` until the target reaches `a_min_target`, at most
    `e_warm_max_batches` of them; nothing when it is there already. Story 19.17b's first run (2026-12-11): 40 blocks at spacing:30 left the LWMA at 2 (from 1, integer
    steps over its window; it reached 4 near 260 blocks). Returns the target, and records it with the batches."""
    miner = c.net.miners[0] if c.net.miners else 0
    t, n = target_of(c, 0, f"{name}: the target before the warm-up"), 0
    while t < CFG["a_min_target"] and n < CFG["e_warm_max_batches"]:
        mine_steered(c, miner, CFG["a_warmup_blocks"], lambda _: f"spacing:{CFG['a_warmup_spacing']}", c.all, f"{name} warm-up")
        n += 1
        t = target_of(c, 0, f"{name}: the target after the warm-up")
    rec["warmup_batches"], rec["target_before"] = n, t
    return t


def level_out(c: Ctx, label: str, node: int = 0) -> int:
    """Before the first `median-plus-one` of a leg: when the last parents' stamps lie too far apart for it (AIP-0001: after batches at 120 or 360 s a block), one window
    of blocks at the target time, all ten sampled. Returns the blocks mined (0 when the mode is allowed already)."""
    p = probe_need(c, node, label, "median_stamp", "future_time_limit", "median_count", "parent_stamps")
    if plus_one_allowed(int(p["median_stamp"]), max(int(x) for x in p["parent_stamps"]), int(p["future_time_limit"])):
        return 0
    return len(mine_steered(c, node, int(p["median_count"]), lambda _: f"spacing:{CFG['target_time_s']}", c.all, label))


def split(c: Ctx, side_a: list[int], side_b: list[int]) -> dict:
    """Ban across the cut for the legs' OWN duration (`ban_s`; agcnet's one-hour ban expired inside leg C in run 3 and node 5 then "lost the race"), then join each
    half into one connected star (`star_dials`) and WAIT until every node of a half holds a connection inside it (`wait_star`). The dial names the hub's ADDRESS
    first (`add-peer`, then `dial-peer`): run 3's node log shows half B's hub with no connection at all for three minutes after a bare `dial-peer` (a node that has
    never seen the hub's address cannot dial it), so half B never settled in E-genesis or E-reorg."""
    import agc_attack as AT
    net = c.net
    pairs = [(i, side_b) for i in side_a] + [(j, side_a) for j in side_b]
    with cf.ThreadPoolExecutor(max_workers=min(8, net.n)) as ex:
        list(ex.map(lambda q: c.L.A.node_cmds(net, q[0], [f"ban-peer {net.pk(j)} {CFG['ban_s']}" for j in q[1]]), pairs))
    AT.wait_no_cross(net, side_a, side_b)
    return {"ban_s": CFG["ban_s"], "a": wait_star(c, side_a), "b": wait_star(c, side_b)}


def star_dials(side: list[int]) -> list[tuple[int, list[int]]]:
    """PURE. Every node of `side` but its first dials the first, so the half is connected whoever mines in it (a lone node dials nothing)."""
    return [(i, [side[0]]) for i in side[1:]]


def dial_commands(net, targets: list[int]) -> list[str]:
    """The console commands that connect to `targets`: each one's ADDRESS first (`add-peer <pk> /ip4/127.0.0.1/tcp/<p2p>`), then `dial-peer <pk>`."""
    return [x for j in targets for x in (f"add-peer {net.pk(j)} /ip4/127.0.0.1/tcp/{net.nodes[j]['p2p']}", f"dial-peer {net.pk(j)}")]


def star_missing(conns: dict[int, list[dict]], side: list[int]) -> list[int]:
    """PURE. The nodes of a half (more than one node) that hold no connection to another node of the same half, from each node's `list-connections` rows."""
    if len(side) < 2:
        return []
    return sorted(i for i in side if not any(r.get("peer") in side and r.get("peer") != i for r in conns.get(i) or []))


def wait_star(c: Ctx, side: list[int]) -> dict:
    """Dial `side` into its star and wait (`star_wait_s`) until every node holds a connection inside the half; dial again once halfway. A half that never connects is
    a Fail naming its nodes: mining into it would only fail later at the settle, with no reason (run 2 and run 3)."""
    net, t0, redialled = c.net, time.monotonic(), False
    for i, targets in star_dials(side):
        c.L.A.node_cmds(net, i, dial_commands(net, targets))
    while True:
        with cf.ThreadPoolExecutor(max_workers=max(1, len(side))) as ex:
            conns = dict(zip(side, ex.map(lambda i: c.L.A.connections(net, i), side)))
        missing = star_missing(conns, side)
        if not missing:
            return {"nodes": side, "seconds": round(time.monotonic() - t0, 1), "redialled": redialled}
        if not redialled and time.monotonic() - t0 > CFG["star_wait_s"] / 2:
            for i, targets in star_dials(side):
                if i in missing or side[0] in missing:
                    c.L.A.node_cmds(net, i, dial_commands(net, targets))
            redialled = True
        if time.monotonic() - t0 > CFG["star_wait_s"]:
            raise c.L.Fail(f"the half {side}: nodes {missing} hold no connection inside the half {CFG['star_wait_s']} s after the star dials (add-peer, dial-peer)")
        time.sleep(1)


def settle_half(c: Ctx, nodes: list[int], want: str, label: str) -> dict:
    """One tip on a half after it mined: `require_single_tip`, and when it does not come, the star dialled again and one more wait, so a half's verdict names
    what failed and does not end on one missed relay."""
    ok, t, waited = c.L.wait_single_tip(c.net, nodes=nodes, timeout=CFG["settle_s"], want=want)
    if ok:
        return next(iter(t.values())) | {"seconds": round(waited, 2)}
    for i, targets in star_dials(nodes):
        c.L.A.node_cmds(c.net, i, dial_commands(c.net, targets))
    return c.L.require_single_tip(c.net, f"{label} (after the star was dialled again)", nodes=nodes, timeout=CFG["settle_s"], want=want)


def unban_quietly(c: Ctx, nodes: list[int]) -> list[str]:
    """Lift every ban on `nodes` (`unban-all-peers`, the console's command: `commands/command/mod.rs` `UnbanAllPeers`), one node at a time; a node whose console
    does not answer is tried ONCE more after `unban_retry_s`. A node that still fails is named in the returned list AND kept in `c.unban_pending`: with the legs'
    12-hour bans a ban left behind would split the next leg silently, so the next leg's start (`require_unbanned`) tries again and fails by name. Never raises
    (this runs in a leg's `finally`)."""
    import agc_attack as AT
    errs: dict[int, str] = {}
    for i in nodes:
        try:
            AT.unban_all(c.net, [i])
        except Exception as e:  # noqa: BLE001
            errs[i] = f"{type(e).__name__}: {e}"
    if errs:
        time.sleep(CFG["unban_retry_s"])
        for i in list(errs):
            try:
                AT.unban_all(c.net, [i])
                del errs[i]
            except Exception as e:  # noqa: BLE001
                errs[i] = f"{type(e).__name__}: {e} (after one retry)"
    c.unban_pending |= set(errs)
    c.unban_pending -= set(nodes) - set(errs)
    return [f"node {i}: {w}" for i, w in sorted(errs.items())]


def require_unbanned(c: Ctx) -> None:
    """A leg's start: the nodes whose bans could not be lifted after the last leg are tried once more; any still failing fails THIS leg by name."""
    if not c.unban_pending:
        return
    errs = unban_quietly(c, sorted(c.unban_pending))
    if errs:
        raise c.L.Fail(f"the bans of nodes {sorted(c.unban_pending)} could not be lifted after the last leg (12-hour bans would split this leg): {'; '.join(errs)}")


def heal(c: Ctx, nodes: list[int], want: str | None, label: str) -> dict:
    """Lift every ban on `nodes`, then wait for one tip (`want`, if given), dialling across after `dial_after_s`."""
    import agc_attack as AT
    t0 = time.monotonic()
    AT.unban_all(c.net, nodes)
    dialled = False
    half = len(nodes) // 2
    while True:
        ok, t, _ = c.L.wait_single_tip(c.net, nodes=nodes, timeout=5, stable=1.0, want=want)
        if ok:
            return {"seconds": round(time.monotonic() - t0, 1), "dialled": dialled, "tip": next(iter(t.values()))}
        if not dialled and time.monotonic() - t0 > CFG["dial_after_s"]:
            for i in nodes[:2]:
                c.L.A.node_cmds(c.net, i, dial_commands(c.net, nodes[half:half + 2]))
            dialled = True
        if time.monotonic() - t0 > CFG["heal_timeout_s"]:
            raise c.L.Fail(f"{label}: no single tip {CFG['heal_timeout_s']} s after the heal: {c.L.fmt(t)}")


def halves_mine(c: Ctx, jobs: list[tuple[str, int, int, object]]) -> dict[str, list[dict]]:
    """Each half mines at once: (name, node, blocks, mode_of)."""
    out: dict[str, list[dict]] = {}
    errs: list[str] = []

    def run(name: str, node: int, blocks: int, mode_of) -> None:
        try:
            rows: list[dict] = []
            while len(rows) < blocks:
                if errs:      # the other half failed: stop at this batch boundary instead of hashing on for nothing (the leg is invalid either way)
                    errs.append(f"half {name}: stopped after {len(rows)} of {blocks} blocks because the other half failed")
                    return
                rows += mine_batch(c, node, min(CFG["batch"], blocks - len(rows)), mode_of(target_of(c, node, f"half {name}")))
            out[name] = rows
        except Exception as e:  # noqa: BLE001
            errs.append(f"half {name}: {type(e).__name__}: {e}")
    ths = [threading.Thread(target=run, args=j, daemon=True) for j in jobs]
    [t.start() for t in ths]
    [t.join() for t in ths]
    if errs:
        raise c.L.Fail("; ".join(errs))
    return out


def forge(c: Ctx, kind: str, nodes: list[int]) -> tuple[list[dict], str]:
    """`agc_pow_forge --kind K` against `nodes`, in order; the forge's own per-node lines and the tail of its stderr. `stamp-over-limit` carries an `--over-limit-s`
    above the expected solve time at the node's target (`over_limit_s_for`), so its stamp is still over the limit when it is submitted."""
    argv = [str(forge_bin(c.L)), "--kind", kind, "--network", "localnet", "--monerod", c.net.monerod, "--xmr-addr", c.net.xmr_addr, "--threads", str(c.threads)]
    if kind == "stamp-over-limit":
        c.over_limit_s = over_limit_s_for(target_of(c, nodes[0], "the forge's target"), c.hashrate)
        argv += ["--over-limit-s", str(c.over_limit_s)]
    for i in nodes:
        argv += ["--grpc", grpc_url(c.net, i)]
    try:
        r = subprocess.run(argv, capture_output=True, text=True, timeout=CFG["forge_timeout_s"])
    except subprocess.TimeoutExpired:
        return [], f"the forge did not finish {kind} within {CFG['forge_timeout_s']} s"
    lines = map_forge_nodes(json_lines(r.stdout), {grpc_url(c.net, i): i for i in nodes})
    return lines, (r.stderr.strip()[-600:] if r.returncode != 0 or not lines else r.stderr.strip()[-200:])


def restart_normally(c: Ctx, node: int, want: str | None) -> dict:
    """Node `node` back on its launcher's own arguments (no `force_sync_peers`): stopped if it runs, started by `start.sh`, and (with `want`) at that tip again."""
    import agc_attack as AT
    try:
        how = AT.stop_node(c.net, node)
    except Exception as e:  # noqa: BLE001. A node that is not running has nothing to stop
        how = f"not running ({type(e).__name__})"
    c.L.A.start_node(c.net, node)
    back = AT.wait_node_tip(c.net, node, want, CFG["sync_timeout_s"]) if want else None
    if want and back is None:
        raise c.L.Fail(f"node {node}, restarted with its own arguments, did not come back to the tip {want[:10]} within {CFG['sync_timeout_s']} s")
    return {"node": node, "stop": how, "back_s": back, "arguments": "its own start.sh (force_sync_peers dropped)"}


def control_resync(c: Ctx, node: int, winners: list[int], want: str) -> dict:
    """The control node: wiped and started with `force_sync_peers` naming winners, so it header-syncs the final chain from genesis; then restarted with its own
    arguments (so it does not keep `force_sync_peers` for the rest of the run), at the same tip."""
    import agc_attack as AT
    AT.wipe_state(c.net, node)
    t0 = time.monotonic()
    AT.start_with_args(c.net, node, AT.force_sync_arg(c.net, winners[:2]))
    s = AT.wait_node_tip(c.net, node, want, CFG["sync_timeout_s"])
    if s is None:
        raise c.L.Fail(f"the control node {node} did not reach the final tip within {CFG['sync_timeout_s']} s of a sync from genesis")
    synced = round(time.monotonic() - t0, 1)
    return {"node": node, "synced_s": synced, "from": "genesis, force_sync_peers " + str(winners[:2]), "restart": restart_normally(c, node, want)}


def restart_one(c: Ctx, node: int, want: str) -> dict:
    """(iii) SIGKILL one node and start it: it re-reads its records and must give the ten's next-height answer."""
    import agc_attack as AT
    pid = c.L.A.kill_node(c.net, node)
    c.L.A.start_node(c.net, node)
    try:
        c.L.A.node_cmds(c.net, node, ["unban-all-peers"], timeout=120)
    except Exception:  # noqa: BLE001. A restored ban list is lifted when the console answers; a console that does not is judged by the tip wait below
        pass
    s = AT.wait_node_tip(c.net, node, want, CFG["sync_timeout_s"])
    if s is None:
        raise c.L.Fail(f"node {node} did not come back to the tip {want[:10]} after its SIGKILL restart")
    return {"node": node, "pid": pid, "back_s": s}


def logs_since(c: Ctx, nodes: list[int], offsets: dict[int, int]) -> dict[int, str | None]:
    """Each node's own log since `offsets` (a rotated, shorter log is read whole), None when the log is not there."""
    out: dict[int, str | None] = {}
    for i in nodes:
        p = c.L.node_log(c.net, i)
        if not p.exists():
            out[i] = None
            continue
        data = p.read_bytes()
        start = offsets.get(i, 0)
        out[i] = data[start if start <= len(data) else 0:].decode(errors="replace")
    return out


def log_forks(c: Ctx, nodes: list[int]) -> dict[int, list[int] | None]:
    """Each node's reorg fork heights from its own log since the leg began (`c.log_offsets`, taken by `run` before each leg), None when the log is not there."""
    return {i: None if t is None else reorg_forks(t) for i, t in logs_since(c, nodes, c.log_offsets).items()}


def log_sizes(c: Ctx) -> dict[int, int]:
    """Each node's file-log size now (0 when absent or unreadable): the start of the running leg's own log reading."""
    out = {}
    for i in c.all:
        try:
            p = c.L.node_log(c.net, i)
            out[i] = p.stat().st_size if p.exists() else 0
        except OSError:
            out[i] = 0
    return out


def leg_e_reorg(c: Ctx, rec: dict, label: str, loser_blocks: int, winner_blocks: int, control: int, from_genesis: bool = False) -> dict:
    """One reorg of E (ii)/(ii-g): (ii) warms the chain to a stated band first; the control is stopped BEFORE the split; the other nine split into the losing half A
    and the winning half B; the loser at spacing:60, the winner longer and steered into leg C's higher band (`bands_for` of the fork's target: never a fixed
    spacing:30, which doubles the target every window); healed; the control header-syncs from genesis and is restarted with its own arguments; then (iii) a SIGKILL
    restart of a loser. The judge: the ten's next-height answers equal the control's, after the heal and after the restart, and every loser's log records the reorg
    from the fork height. A failure lifts every ban and puts the control back on its own arguments before it is raised."""
    L, net = c.L, c.net
    if not from_genesis:
        rec["warm_up"] = warm_to(c, CFG["e_reorg_band"], f"{label}: warm-up")
    base = L.require_single_tip(net, f"{label}: before the split", timeout=CFG["settle_s"])
    if from_genesis and base["height"] != 0:
        raise L.Fail(f"{label}: block 1 can be replaced only from a fresh chain at height 0, not {base['height']}")
    band_b = bands_for(target_of(c, 0, f"{label}: the fork's target"))["b"]
    rec.update({"fork": base, "loser_blocks": loser_blocks, "winner_blocks": winner_blocks, "control": control, "winner_band": band_b})
    rest = [i for i in c.all if i != control]
    side_a, side_b = rest[:len(rest) // 2], rest[len(rest) // 2:]
    control_normal = False
    try:
        rec["control_stop"] = stop_control(c, control)
        rec["split"] = split(c, side_a, side_b)
        out = halves_mine(c, [("a", side_a[0], loser_blocks, lambda t: f"spacing:{CFG['e_loser_spacing']}"),
                              ("b", side_b[0], winner_blocks, lambda t: f"spacing:{spacing_for(t, band_b)}")])
        ta = settle_half(c, side_a, out["a"][-1]["hash"], f"{label}: half A")
        tb = settle_half(c, side_b, out["b"][-1]["hash"], f"{label}: half B")
        rec["halves"] = {"a": {"nodes": side_a, "tip": ta, "sample": sample(c, side_a, f"{label}: half A cut")},
                         "b": {"nodes": side_b, "tip": tb, "sample": sample(c, side_b, f"{label}: half B cut")}}
        at_cut = log_sizes(c)
        rec["heal"] = heal(c, rest, out["b"][-1]["hash"], label)
        rec["control_sync"] = control_resync(c, control, side_b, out["b"][-1]["hash"])
        control_normal = True
        rec["after_heal"] = sample(c, c.all, f"{label}: after the heal, against the control", control=control)
        rec["restart"] = restart_one(c, side_a[-1], out["b"][-1]["hash"])
        rec["after_restart"] = sample(c, c.all, f"{label}: after the restart, against the control", control=control)
    finally:
        rec["cleanup_unban_errors"] = unban_quietly(c, rest)
        if not control_normal:
            try:
                rec["cleanup_control"] = restart_normally(c, control, None)
            except Exception as e:  # noqa: BLE001
                rec["cleanup_control"] = {"error": f"{type(e).__name__}: {e}"}
    forks = log_forks(c, side_a + side_b)
    rec["reorg_forks_in_logs"] = {str(i): f for i, f in forks.items()}
    switches = {i: None if t is None else tip_switches(t) for i, t in logs_since(c, side_a + side_b, at_cut).items()}
    rec["tip_switches_in_logs"] = {str(i): f for i, f in switches.items()}
    lost, won = (ta["height"], ta["hash"]), (tb["height"], tb["hash"])
    # `settle_half` returned only once every node of its half was on that half's tip: that is each node's place at the cut
    forks = with_witnessed_switch(forks, switches, base["height"], won, lost, {**{i: lost for i in side_a}, **{i: won for i in side_b}})
    rr = reorg_record_verdict({i: (ta["height"] - base["height"]) for i in side_a}, side_b, forks, base["height"])
    rec["reorg_record"] = rr
    samples = [rec["halves"]["a"]["sample"], rec["halves"]["b"]["sample"], rec["after_heal"], rec["after_restart"]]
    rec.update(fold_samples(combine([rr]), samples))
    return rec


def stop_control(c: Ctx, node: int) -> dict:
    import agc_attack as AT
    return AT.stop_node(c.net, node)


def leg_A(c: Ctx, rec: dict) -> None:
    L, net = c.L, c.net
    pre = first_warm_up(c, rec, "A") >= CFG["a_min_target"]
    kinds: dict[str, dict] = {}
    for kind in FORGE_KINDS:
        if not pre:
            break
        before = L.agc_tips(net)
        lines, err = forge(c, kind, c.all)
        time.sleep(2)
        after = L.agc_tips(net)
        v = refusal_verdict(lines, net.n, before, after, forge_error=err)
        kinds[kind] = {**v, "lines": lines, "forge_stderr": err}
        c.say(f"A {kind}: {v['verdict']} ({len(lines)} answers){': ' + clip(' | '.join(v['reasons'])) if v['verdict'] != 'green' else ''}"
              f"{' FINDING: ' + clip(v['findings'][0]) if v['findings'] else ''}")
    ctrl_line = None
    if pre:
        lines, err = forge(c, "honest", [0])
        ctrl_line = (lines or [{"accepted": None, "error": err}])[0]
        rec["control"] = {"line": ctrl_line, "forge_stderr": err}
        if ctrl_line.get("accepted") is True:
            rec["control"]["one_tip"] = L.require_single_tip(net, "A: the honest control", timeout=CFG["settle_s"], want=ctrl_line.get("block_hash"))
            # the control is stamped at the clock, and no block may go back from there (AIP-0001): this leg is the last
    rec["kinds"] = kinds
    rec.update(leg_a_verdict(kinds, ctrl_line, pre))
    rec["after"] = sample(c, c.all, "A: after the control")


def leg_B(c: Ctx, rec: dict) -> None:
    import agc_attack as AT
    L, net = c.L, c.net
    iso = 0
    nine = [i for i in c.all if i != iso]
    honest_miner = nine[0]
    rec.update({"isolated": iso, "honest_miner": honest_miner, "work_measure": "target (ChainRecord.target_difficulty summed, agc_state/mod.rs)", "ks": {}})
    first_warm_up(c, rec, "B")
    for k in CFG["b_ks"]:
        krec: dict = {}
        rec["ks"][str(k)] = krec
        base = L.require_single_tip(net, f"B k={k}: before", timeout=CFG["settle_s"])
        krec["fork"] = base
        try:
            krec["split"] = split(c, [iso], nine)
            withheld = [mine_one_sampled(c, iso, f"spacing:{CFG['b_spacing']}") for _ in range(k)]
            honest = [mine_one_sampled(c, honest_miner, f"spacing:{CFG['b_spacing']}")]
            krec.update(withheld=withheld, honest=honest)
            L.require_single_tip(net, f"B k={k}: the nine", nodes=nine, timeout=CFG["settle_s"], want=honest[-1]["hash"])
            try:
                pred = {m: withheld_winner(withheld, honest, m) for m in ("target", "achieved")}
            except ValueError as e:
                raise L.Fail(f"B k={k}: the prediction cannot be made: {e}") from e
            predicted = pred["target"]
            krec["predicted"] = pred
            if pred["target"] != pred["achieved"]:
                krec["finding_measures_disagree"] = (f"the target measure (the node's) predicts {pred['target']}, the achieved difficulty {pred['achieved']}: judged by "
                                                     "the target; recorded for the room")
            AT.unban_all(net, c.all)
            want = {"withheld": withheld[-1]["hash"] if withheld else None, "honest": honest[-1]["hash"]}.get(predicted)
            if want:
                ok, _, _ = L.wait_single_tip(net, timeout=CFG["heal_timeout_s"], stable=CFG["b_settle_s"], want=want)
                krec["reached_predicted_tip"] = ok
            else:
                time.sleep(CFG["b_settle_s"])
            tips = L.agc_tips(net)
            stuck = sorted(i for i, t in tips.items() if t and str(t.get("health", "")).startswith("stuck:"))
            v = leg_b_verdict(predicted, {i: (t or {}).get("hash") for i, t in tips.items()}, withheld[-1]["hash"] if withheld else None, honest[-1]["hash"], iso,
                              stuck, n=net.n)
            krec.update(on={str(i): (t or {}).get("hash") for i, t in tips.items()}, tip_verdict=v)
            more = mine_batch(c, honest_miner, 1, f"spacing:{CFG['b_spacing']}")      # one more honest block: a tie is decided, and every node is on one tip again
            krec["resolved_by"] = more[-1]["hash"]
            heal(c, c.all, more[-1]["hash"], f"B k={k}: after")
        finally:
            krec["cleanup_unban_errors"] = unban_quietly(c, c.all)
        forks = log_forks(c, c.all)
        krec["reorg_forks_in_logs"] = {str(i): f for i, f in forks.items()}
        expected, others = leg_b_reorgs_expected(predicted, k, iso, c.all)
        krec["reorg_record"] = reorg_record_verdict(expected, others, forks, base["height"])
        krec["after"] = sample(c, c.all, f"B k={k}: after")
        krec.update(fold_samples(combine([v, krec["reorg_record"]]), [krec["after"]]))
        c.say(f"B k={k}: predicted {pred}, verdict {krec['verdict']}{': ' + clip(' | '.join(krec['reasons'])) if krec.get('reasons') else ''}")
    rec.update(combine([{**x, "reasons": [f"k={k}: {r}" for r in x.get("reasons", [])]} for k, x in rec["ks"].items()]))


def leg_C(c: Ctx, rec: dict) -> None:
    import agc_attack as AT
    L, net, a = c.L, c.net, c.a
    a.blocks_a, a.blocks_b = AT.past_cap_depths(c.consts["MAX_REWIND_DEPTH"], c.consts["ROOT_WINDOW_LEN"])
    rec["warm_up"] = warm_to(c, CFG["c_fork_band"], "C: warm-up")      # the bands follow the fork's target: start from a stated band, not from E (ii)'s winner's
    base = L.require_single_tip(net, "C: before the split", timeout=CFG["settle_s"])
    fork_target = target_of(c, 0, "C: the fork's target")
    bands = bands_for(fork_target)
    rec.update({"fork": base, "fork_target": fork_target, "bands": bands, "losing_blocks": a.blocks_a, "winning_blocks": a.blocks_b,
                "expected_finding": "at target 1 no loser reported stuck (5.12); above 1 with a heavier winner prefix Story 18.13's report should fire"})
    half_a, half_b = net.half("a"), net.half("b")
    try:
        rec["split"] = split(c, half_a, half_b)
        t_cut = time.monotonic()
        out = halves_mine(c, [("a", half_a[0], a.blocks_a, lambda t: f"spacing:{spacing_for(t, bands['a'])}"),
                              ("b", half_b[0], a.blocks_b, lambda t: f"spacing:{spacing_for(t, bands['b'])}")])
        sa = settle_half(c, half_a, out["a"][-1]["hash"], "C: half A")
        sb = settle_half(c, half_b, out["b"][-1]["hash"], "C: half B")
        rec["targets_at_tips"] = {"a": target_of(c, half_a[0], "C: half A's tip"), "b": target_of(c, half_b[0], "C: half B's tip")}
        rec["mined_s"] = round(time.monotonic() - t_cut, 1)
        t_heal = time.monotonic()
        AT.unban_all(net, c.all)
        sub: dict = {}
        rec["past_cap"] = sub.setdefault("past_cap", {})
        AT.past_cap_recovery(a, net, sub, half_a, half_b, sa, sb, out["a"], base["height"], t_heal)
    finally:
        rec["cleanup_unban_errors"] = unban_quietly(c, c.all)
    loser_health, repaired = leg_c_readings(rec["past_cap"], half_a)
    tips = L.agc_tips(net, half_b)
    moved = sorted(i for i, t in tips.items() if not t or (L.hash_at(net, i, sb["height"]) != sb["hash"]))
    rec.update(stuck_verdict(loser_health, moved, repaired))
    rec["after"] = sample(c, c.all, "C: after the recovery")
    if rec["verdict"] != "green":
        rec["finding_to_file"] = "a loser past the cap above difficulty 1 did not report stuck: file it with an owner (the room); do not retune the bands"


def leg_D(c: Ctx, rec: dict) -> None:
    L, net = c.L, c.net

    def outcomes(lines: list[dict]) -> dict[int, bool | None]:
        return {l["node"]: l.get("accepted") for l in lines if isinstance(l.get("node"), int)}

    def probe_all(label: str) -> dict:
        t_before = time.time()
        with cf.ThreadPoolExecutor(max_workers=net.n) as ex:
            probes = dict(zip(c.all, ex.map(lambda i: probe(c, i), c.all)))
        t_after = time.time()
        return {"label": label, "per_node": clock_offsets(probes, t_before, t_after)}

    def accepted_everywhere(mode: str) -> tuple[dict[int, bool | None], dict]:
        before = probe_all(f"before {mode}")
        row = mine_batch(c, 0, 1, mode)[-1]
        ok, t, _ = L.wait_single_tip(net, timeout=CFG["settle_s"], want=row["hash"])
        return tip_acceptance(t, row), {"row": row, "stamp": row.get("stamp"), "nodes_before": before, "one_tip": ok}

    L.require_single_tip(net, "D: before", timeout=CFG["settle_s"])
    rec["clock_offset"] = ("one machine: the nodes and the driver read one clock. Each node's offset is measured from its probe where its template stamp is its clock "
                           "(above median + 1), per node in `nodes_before`; where it is median + 1 the record says `not measured`")
    rec["level_out"] = level_out(c, "D: level stamps")
    at_median, _ = forge(c, "stamp-at-median", c.all)
    plus_one, rec["median_plus_one"] = accepted_everywhere("median-plus-one")
    over, _ = forge(c, "stamp-over-limit", c.all)
    limit, rec["limit"] = accepted_everywhere(f"limit:{CFG['d_limit_margin_s']}")
    rec["stamp_at_median"], rec["stamp_over_limit"] = at_median, over
    rec["over_limit_s"] = {"value": c.over_limit_s, "why": "the forge's stamp is the clock plus the limit plus this many seconds: 5 s by default, more at a high target so "
                           "the stamp is still over the limit when it is submitted (over_limit_s_for); the node's refusal is the same rule either way"}
    rec["nodes_after"] = probe_all("after")
    rec.update(stamp_pair_verdict(plus_one, outcomes(at_median), limit, outcomes(over), net.n))
    rec["after"] = sample(c, c.all, "D: after")


def one_by_one(c: Ctx, schedule: list[tuple[int, str]], label: str) -> list[tuple[int, int]]:
    """Mine `schedule` (node, mode) block by block: each block's target is the node's own answer just before it; the next miner must have the block before it mines
    (a timeout is a Fail); every `e_sample_all_every` blocks the ten reach one tip and are sampled. The series is (height, target), with the next height's answer last."""
    L, net = c.L, c.net
    pts: list[tuple[int, int]] = []
    for n, (node, mode) in enumerate(schedule):
        row = mine_one_sampled(c, node, mode)
        pts.append((int(row["height"]), int(row["target"])))
        if (n + 1) % CFG["e_sample_all_every"] == 0 or n + 1 == len(schedule):
            L.require_single_tip(net, f"{label} @{row['height']}", timeout=CFG["settle_s"], want=row["hash"])
            require_sample(c, c.all, f"{label} @{row['height']}")
        else:
            nxt = schedule[(n + 1) % len(schedule)][0]
            ok, t, _ = L.wait_single_tip(net, nodes=[nxt], timeout=CFG["settle_s"], want=row["hash"])
            if not ok:
                raise L.Fail(f"{label}: node {nxt} did not reach block {row['height']} ({row['hash'][:10]}) within {CFG['settle_s']} s before its turn: {L.fmt(t)}")
    nxt = probe_need(c, 0, f"{label}: the next height", "height", "target_difficulty")
    pts.append((int(nxt["height"]), int(nxt["target_difficulty"])))
    return pts


def leg_E_stay(c: Ctx, rec: dict) -> None:
    L, net = c.L, c.net
    if not c.permille:
        rec.update(verdict="not run", reasons=[NOT_RUN_NO_CAP])
        return
    majority, honest = list(range(CFG["e_majority"])), list(range(CFG["e_majority"], net.n))
    rec.update({"cap_permille": c.permille, "warmup_band": [CFG["e_warmup_target"], CFG["e_warmup_target"] * CFG["e_band_up"]], "majority": majority, "honest": honest,
                "mult_threshold": mult_threshold(c.permille), "not_closed": "DW-1912 stays open, bounded by the length of a stay (D-857 (b))"})
    stays: dict = {}
    rec["stays"] = stays
    for stay in CFG["e_stays"]:
        srec: dict = {}
        stays[str(stay)] = srec
        srec["warm_up"] = warm_to(c, (CFG["e_warmup_target"], CFG["e_warmup_target"] * CFG["e_band_up"]), f"E (iv) warm-up before {stay}")
        srec["level_out"] = level_out(c, f"E (iv) level stamps before {stay}")
        sched = stay_schedule(stay, majority, honest)
        pts = one_by_one(c, sched, f"E (iv) stay {stay}")
        v = stay_verdict(pts, c.permille, pts[0][1], stay)
        srec.update(v, first_target=pts[0][1], last_target=pts[-1][1], series=pts)
        srec["return"] = len(mine_batch(c, honest[0], CFG["e_return_blocks"], f"spacing:{CFG['target_time_s']}"))
        c.say(f"E (iv) stay {stay}: {v['verdict']}, max ratio {v['max_ratio']}, at the bound: {v['cap_bound_mult']} multiplicative, {v['cap_bound_floor']} +1 floor")
    # the explicit warm-down after the last stay, to E (i)'s band (the multiplicative regime), and the honest control there
    rec["warm_down"] = warm_to(c, CFG["e_stamps_band"], "E (iv) warm-down after the stays", CFG["e_warmdown_spacing"])
    control = [(i % net.n, f"spacing:{CFG['target_time_s']}") for i in range(CFG["e_control_blocks"])]
    pts = one_by_one(c, control, "E (iv) honest control")
    rec["control"] = {**honest_control_verdict(pts, c.permille), "series": pts, "band": list(CFG["e_stamps_band"])}
    rec.update(combine([rec["control"]] + list(stays.values())))


def leg_E_stamps(c: Ctx, rec: dict) -> None:
    L, net = c.L, c.net
    if not c.permille:
        rec.update(verdict="not run", reasons=[NOT_RUN_NO_CAP])
        return
    rec["warm_up"] = warm_to(c, CFG["e_stamps_band"], "E (i) warm-up", CFG["e_warmdown_spacing"])
    rec["level_out"] = level_out(c, "E (i) level stamps")
    base = L.require_single_tip(net, "E (i): before", timeout=CFG["settle_s"])
    half_a, half_b = net.half("a"), net.half("b")
    rec.update(fork=base, start_target=target_of(c, half_a[0], "E (i): the fork's target"), band=list(CFG["e_stamps_band"]))
    out: dict = {}
    errs: list[str] = []

    def run_a() -> None:      # median-plus-one, block by block: its series is the node's own answer before each block
        try:
            pts, rows = [], []
            for n in range(CFG["e_stamp_blocks"]):
                if errs:      # half b failed: stop here (the leg is invalid either way)
                    return
                row = mine_one_sampled(c, half_a[0], "median-plus-one")
                rows.append(row)
                pts.append((int(row["height"]), int(row["target"])))
                ok, t, _ = L.wait_single_tip(net, nodes=half_a, timeout=CFG["settle_s"], want=row["hash"])
                if not ok:
                    raise L.Fail(f"E (i) half a: the half did not reach block {row['height']} within {CFG['settle_s']} s: {L.fmt(t)}")
                if (n + 1) % CFG["e_sample_all_every"] == 0:
                    sample(c, half_a, f"E (i) half a @{row['height']}")
            nxt = probe_need(c, half_a[0], "E (i) half a: the next height", "height", "target_difficulty")
            pts.append((int(nxt["height"]), int(nxt["target_difficulty"])))
            out["a"] = {"rows": rows, "series": pts}
        except Exception as e:  # noqa: BLE001
            errs.append(f"half a: {type(e).__name__}: {e}")

    def run_b() -> None:      # limit, in batches: the series is the node's answer before each batch (a gap the compound bound covers)
        try:
            pts, rows = [], []
            while len(rows) < CFG["e_stamp_blocks"]:
                if errs:      # half a failed: stop here
                    return
                got = mine_batch(c, half_b[0], min(CFG["batch"], CFG["e_stamp_blocks"] - len(rows)), f"limit:{CFG['d_limit_margin_s']}")
                rows += got
                pts.append((int(got[0]["height"]), int(got[0]["target"])))
                L.require_single_tip(net, "E (i) half b", nodes=half_b, timeout=CFG["settle_s"], want=rows[-1]["hash"])
                sample(c, half_b, f"E (i) half b @{rows[-1]['height']}")
            nxt = probe_need(c, half_b[0], "E (i) half b: the next height", "height", "target_difficulty")
            pts.append((int(nxt["height"]), int(nxt["target_difficulty"])))
            out["b"] = {"rows": rows, "series": pts}
        except Exception as e:  # noqa: BLE001
            errs.append(f"half b: {type(e).__name__}: {e}")
    try:
        rec["split"] = split(c, half_a, half_b)
        ths = [threading.Thread(target=run_a, daemon=True), threading.Thread(target=run_b, daemon=True)]
        [t.start() for t in ths]
        [t.join() for t in ths]
        if errs:
            raise L.Fail("E (i): " + "; ".join(errs))
        rec["heal"] = heal(c, c.all, None, "E (i)")
    finally:
        rec["cleanup_unban_errors"] = unban_quietly(c, c.all)
    rec["after"] = sample(c, c.all, "E (i): after the heal")
    h = rec["heal"]["tip"]["hash"]
    rec["winner"] = "a" if h == out["a"]["rows"][-1]["hash"] else ("b" if h == out["b"]["rows"][-1]["hash"] else "neither tip")
    rec["half_a"] = {**stamps_half_verdict(out["a"]["series"], c.permille), "series": out["a"]["series"], "mode": "median-plus-one"}
    rec["half_b"] = {**rise_cap_verdict(out["b"]["series"], c.permille), **{f"cap_bound_{k}": v for k, v in cap_bound_counts(out["b"]["series"], c.permille).items()},
                     "note": "recorded beside half A's: a limit-stamped half can drive the cap too, so half A's count shows the cap held under median-plus-one stamps, "
                             "not that those stamps alone drove it", "series": out["b"]["series"], "mode": f"limit:{CFG['d_limit_margin_s']}"}
    rec.update(combine([rec["half_a"], rec["half_b"]]))


def allow_block_range(c: Ctx, node: int, want: str) -> dict:
    """F3: `get_agc_block_range` allowed on `node` (the forge's first `--grpc`, whose template and previous block it reads): the node stopped, its config.toml
    edited (`with_block_range_allowed`), started on its own `start.sh`, back at `want` and holding a connection. Recorded; a node already allowing it is left
    running. If the write, the start or the wait fails, the ORIGINAL config.toml is put back and the node started again on it, and the error is raised (the caller
    makes it leg A's `invalid`; the other legs run)."""
    import agc_attack as AT
    cfg = Path(c.net.nodes[node]["dir"]) / "localnet" / "config" / "config.toml"
    original = cfg.read_text()
    text, changed = with_block_range_allowed(original)
    if not changed:
        return {"node": node, "config": str(cfg), "changed": False}
    stop = AT.stop_node(c.net, node)
    try:
        cfg.write_text(text)
        c.L.A.start_node(c.net, node)
        # DW-2362: a tip over gRPC comes before the console's status line, and a command typed before that line is refused (`ensure_shell`)
        if AT.wait_first_answer(c.net, node) is None:
            raise c.L.Fail(f"node {node}, restarted with get_agc_block_range allowed, never showed its status line")
        back = AT.wait_node_tip(c.net, node, want, CFG["sync_timeout_s"])
        if back is None:
            raise c.L.Fail(f"node {node}, restarted with get_agc_block_range allowed, did not come back to the tip {want[:10]}")
        others = [i for i in c.all if i != node]
        t0 = time.monotonic()
        while not c.L.A.connections(c.net, node):      # every tip is the genesis here, so one tip proves nothing about its peers: it must hold a connection again
            if time.monotonic() - t0 > CFG["star_wait_s"]:
                raise c.L.Fail(f"node {node}, restarted with get_agc_block_range allowed, holds no connection {CFG['star_wait_s']} s later")
            c.L.A.node_cmds(c.net, node, dial_commands(c.net, others[:2]))
            time.sleep(3)
        c.L.require_single_tip(c.net, "after get_agc_block_range was allowed on the forge's node", timeout=CFG["settle_s"], want=want)
    except Exception as e:
        restored = {"restored_config": False}
        try:
            try:
                AT.stop_node(c.net, node)
            except Exception:  # noqa: BLE001. A node that did not start has nothing to stop
                pass
            cfg.write_text(original)
            restored["restored_config"] = True
            c.L.A.start_node(c.net, node)
            restored["back_s"] = AT.wait_node_tip(c.net, node, want, CFG["sync_timeout_s"])
        except Exception as e2:  # noqa: BLE001
            restored["restore_error"] = f"{type(e2).__name__}: {e2}"
        raise c.L.Fail(f"get_agc_block_range could not be allowed on node {node}: {type(e).__name__}: {e}; restore: {restored}") from e
    return {"node": node, "config": str(cfg), "changed": True, "stop": stop, "back_s": back, "connected_s": round(time.monotonic() - t0, 1),
            "why": "the forge's replayed-monero-work reads the previous block's bytes through get_agc_block_range; the mining preset does not allow it (run 3: 0 answers)"}


def run(a, net, res: dict, L) -> None:
    """The legs. Each leg's failure (a Fail or any other exception) is THAT leg's `invalid`, with its partial record kept; the run goes on while the network reaches one
    tip, and records the legs after an unusable network as `not run`. Every sample a leg took is folded into its verdict. The liveness checks run after it returns."""
    import agc_attack as AT
    Fail = L.Fail
    if net.n != CFG["nodes"]:
        raise Fail(f"pow-legs is a TEN-node drill; this network has {net.n} nodes")
    if not net.cfg.get("free_difficulty"):
        raise Fail("the network was not started with the free-difficulty profile (testnet.json has no \"free_difficulty\": true): run it through pow_legs.py")
    if not forge_bin(L).exists():
        raise Fail(f"{forge_bin(L)} is missing: cargo build --release -p agc_node --features '{FEATURES} {NODE_EXTRA_FEATURES}' --example agc_pow_forge")
    try:
        wanted = parse_legs(getattr(a, "pow_legs", None))
    except ValueError as e:
        raise Fail(str(e)) from e
    consts = dict(zip(("MAX_REWIND_DEPTH", "ROOT_WINDOW_LEN", "MAX_BRANCH_LEN"), L.LV.need(L.K, "MAX_REWIND_DEPTH", "ROOT_WINDOW_LEN", "MAX_BRANCH_LEN")))
    permille = cap_permille_from_manifest(MANIFEST.read_text()) if MANIFEST.exists() else None      # Story 19.3's cap, read at run time (never typed)
    threads = int(getattr(a, "pow_threads", 0) or max(1, (os.cpu_count() or 2) // 2))
    hashrate = float(getattr(a, "pow_hashrate", 0) or CFG["hashrate_default_hs"])
    c = Ctx(a, net, res, L, permille, consts, threads, hashrate)
    res.update({"scope": SCOPE, "constants": consts, "cap_permille": permille, "cap_source": str(MANIFEST.relative_to(REPO)), "threads": threads, "legs_asked": wanted,
                "hashrate_for_timeouts": hashrate, "work_measure": "the sum of ChainRecord.target_difficulty (node/base_layer/core/src/chain_storage/agc_state/mod.rs)"})
    if permille is not None and permille <= 1000:
        raise Fail(f"the genesis manifest's rise cap is {permille} permille: not a cap above 1 (plan_problems refuses it; leg E has nothing to judge against)")
    if not permille:
        res["notes"] = [NOT_RUN_NO_CAP]
    tip = L.require_single_tip(net, "start", timeout=60)
    first = probe_need(c, 0, "start", "future_time_limit")
    gstamp = (first.get("parent_stamps") or [None])[0] if tip["height"] == 0 else None
    res["genesis"] = {"tip": tip, "first_probe": first, "genesis_stamp_read": gstamp,
                      "stamp_room_60s_blocks": stamp_room_blocks(int(gstamp), int(time.time()), int(first["future_time_limit"]), CFG["target_time_s"]) if gstamp else None}
    if leg_asked("E-genesis", wanted) and permille and tip["height"] != 0:
        raise Fail(f"leg E replaces block 1 first: it needs a FRESH network at height 0, not {tip['height']}")
    L.require_healthy(net)
    block_range_error = None
    if "A" in wanted:      # F3: the forge's replayed-monero-work reads the previous block through get_agc_block_range, which the mining preset does not allow
        try:            # (D's stamp kinds read only get_agc_header_range, which the preset allows: the route is needed for A alone)
            res["block_range_allowed"] = allow_block_range(c, 0, tip["hash"])
        except Exception as e:  # noqa: BLE001. Leg A's `invalid`, by name; every other leg runs
            block_range_error = f"get_agc_block_range could not be allowed on node 0, so replayed-monero-work cannot be built: {type(e).__name__}: {e}"
            res["block_range_allowed"] = {"error": block_range_error}
    parts: dict[str, dict] = {}
    res["legs"] = parts
    control = net.n - 1
    deep = consts["MAX_REWIND_DEPTH"] - CFG["e_depth_below_cap"]

    def e_reorg(rec: dict) -> None:
        rec["depths"] = {}
        for d in (CFG["e_depth_small"], deep):
            sub: dict = {}
            rec["depths"][str(d)] = sub
            leg_e_reorg(c, sub, f"E (ii) depth {d}", d, d + CFG["e_winner_extra"], control)
        rec.update(combine([{**x, "reasons": [f"depth {d}: {r}" for r in x.get("reasons", [])]} for d, x in rec["depths"].items()]))

    def e_genesis(rec: dict) -> None:
        leg_e_reorg(c, rec, "E (ii-g) block 1 replaced", CFG["e_genesis_a"], CFG["e_genesis_b"], control, from_genesis=True)

    def recorded(name: str, leg):      # C and E-reorg only: their own node stops excuse the boxes of them in liveness L4/L6
        def run_recorded(rec):
            with L.A.recording_stops(name):
                leg(rec)
        return run_recorded

    legs = {"E-genesis": e_genesis, "A": lambda r: leg_A(c, r), "B": lambda r: leg_B(c, r), "E-reorg": recorded("E-reorg", e_reorg), "C": recorded("C", lambda r: leg_C(c, r)),
            "E-stay": lambda r: leg_E_stay(c, r), "E-stamps": lambda r: leg_E_stamps(c, r), "D": lambda r: leg_D(c, r)}
    started = time.strftime("%Y-%m-%d %H:%M:%S %z")

    def write(after: str) -> None:      # F1: the whole record so far, atomically, after EVERY leg (a run stopped or killed keeps each finished leg)
        try:
            write_progress(RESULTS / PROGRESS_FILE, {"leg": LEG, "story": "19.17b", "started": started, "written_after_leg": after,
                                                     "written_at": time.strftime("%Y-%m-%d %H:%M:%S %z"), "pow_legs": res})
        except (OSError, TypeError, ValueError) as e:      # a record that cannot be written or serialised is warned about; the run goes on
            c.say(f"WARNING: the progress record was not written ({type(e).__name__}: {e})")

    def begin(name: str) -> None:
        c.leg_samples = []
        c.log_offsets = log_sizes(c)
        c.guard_stamps = guard_on(name)      # F2: every leg before E-stamps must keep the back-dated stamp room
        require_unbanned(c)

    def after_failure(rec: dict) -> bool:
        rec["cleanup_unban_errors_after_failure"] = unban_quietly(c, c.all)
        ok, t, _ = L.wait_single_tip(net, timeout=CFG["heal_timeout_s"], stable=CFG["b_settle_s"])
        rec["network_after_failure"] = L.fmt(t)
        return ok

    unusable = run_legs(LEG_ORDER, wanted, legs, parts, c.say, write, begin=begin, fold=lambda rec: fold_samples(rec, c.leg_samples), after_failure=after_failure,
                        skip=lambda name: NOT_RUN_NO_CAP if name.startswith("E") and not permille else (block_range_error if name == "A" else None))
    c.guard_stamps = False
    if c.unban_pending:      # a ban the last leg could not lift is named in the record (its leg's `cleanup_unban_errors` says why)
        res["unban_pending_after_legs"] = sorted(c.unban_pending)
    if not unusable:
        # L1 reads the highest block mine() returned: end ABOVE every branch any leg mined, so the last mined block is the chain's tip.
        c.leg_samples = []
        top = max((h for h, _ in L.MINED), default=0)
        tip = L.require_single_tip(net, "before the final blocks", timeout=CFG["settle_s"])
        rows = mine_batch(c, 0, max(CFG["final_blocks"], top - tip["height"] + 1), "template")      # the clock's own stamp: the legs before leave the chain at the clock
        L.require_single_tip(net, "final", timeout=CFG["settle_s"], want=rows[-1]["hash"])
        res["final_sample"] = sample(c, c.all, "final")
        final_part = fold_samples({"verdict": "green", "reasons": []}, [res["final_sample"]])
    else:
        final_part = {"verdict": "not run", "reasons": [f"the network no longer reached one tip after leg {unusable}"]}
    v = overall({**parts, "final-sample": final_part})
    res["pow_legs_verdict"] = {**v, "by": "the pure judges of pow_legs.py over each node's own answers, every sample folded in; never this prose"}
    write("final-sample")
    if v["verdict"] != "green":
        raise Fail(f"pow-legs is {v['verdict'].upper()}: " + " | ".join(v["reasons"][:6]))
    c.say("GREEN (before the liveness checks)")


# ---------------------------------------------------------------------------------------------------------------------------------------------
# the driver (OWED)
# ---------------------------------------------------------------------------------------------------------------------------------------------
def git(*args: str) -> str:
    return subprocess.run(["git", "-C", str(REPO), *args], capture_output=True, text=True).stdout.strip()


def free_mb() -> int:
    for ln in Path("/proc/meminfo").read_text().splitlines():
        if ln.startswith("MemAvailable:"):
            return int(ln.split()[1]) // 1024
    return 0


def measure_hashrate(threads: int) -> float | None:
    """The miner's own measurement (`agc_miner --hashrate-seconds`), or None (the stated rate is used, and said) when the miner is missing, fails, times out or
    names no `hashes_per_second`."""
    miner = REPO / "node" / "target" / "release" / "agc_miner"
    if not miner.exists():
        return None
    try:
        r = subprocess.run([str(miner), "--hashrate-seconds", str(CFG["hashrate_seconds"]), "--threads", str(threads)], capture_output=True, text=True,
                           timeout=CFG["hashrate_timeout_s"])
    except (subprocess.TimeoutExpired, OSError):
        return None
    rows = [x for x in json_lines(r.stdout) if x.get("hashes_per_second") is not None]
    try:
        return float(rows[-1]["hashes_per_second"]) if r.returncode == 0 and rows else None
    except (TypeError, ValueError):
        return None


def print_constants() -> dict:
    """`agc_node --print-constants` (the run's node figures), or {} (the plan then reads the manifest, and says so) when it fails or is not JSON."""
    try:
        r = subprocess.run([str(REPO / "node" / "target" / "release" / "agc_node"), "--print-constants", "--network", "localnet"], capture_output=True, text=True,
                           timeout=CFG["constants_timeout_s"])
        return json.loads(r.stdout) if r.returncode == 0 else {}
    except (subprocess.TimeoutExpired, OSError, ValueError):
        return {}


def drive_verdict(code: int, doc: dict, failed_step: str | None) -> str:
    """PURE. The driver's reading of `agc_live.py pow-legs`'s result file (`run_leg` writes `verdict` "PASS"/"FAIL" and `liveness_verdict` "pass"/"fail"; the leg's
    record sits under `pow_legs`): GREEN only on exit 0, PASS, liveness pass and the judges' green; INVALID when a step failed before the leg, no record was read,
    or only the PARTIAL record of a run that was stopped or killed was read (`partial`: the progress file, F1) and no leg in it is red; RED otherwise, and a
    partial record with a red leg is RED (a red already recorded is never hidden by the stop; `partial_summary` names the legs missing)."""
    leg = doc.get("pow_legs") or {}
    green = code == 0 and doc.get("verdict") == "PASS" and doc.get("liveness_verdict") == "pass" and (leg.get("pow_legs_verdict") or {}).get("verdict") == "green"
    if green:
        return "green"
    if doc.get("partial"):
        return "red" if any((r or {}).get("verdict") == "red" for r in (leg.get("legs") or {}).values()) else "invalid"
    return "invalid" if failed_step or not doc else "red"


def partial_summary(doc: dict, legs_asked: list[str]) -> str | None:
    """PURE. For a partial record: its red legs and the legs of the run order (for the letters asked) it holds no finished verdict for, by name; None otherwise."""
    if not doc.get("partial"):
        return None
    legs = (doc.get("pow_legs") or {}).get("legs") or {}
    red = [n for n, r in legs.items() if (r or {}).get("verdict") == "red"]
    missing = [n for n in LEG_ORDER if leg_asked(n, legs_asked) and (legs.get(n) or {}).get("verdict") in (None, "running")]
    return (f"a PARTIAL record (the run was stopped): red legs {red or 'none'}; legs with no finished verdict: {missing or 'none'}; "
            + str(doc.get("why") or ""))


def read_result(run_dir: Path, results: Path, started: float) -> dict:
    """The leg's result for the driver: agc_live's own file (written at the end), else the run's PROGRESS file (written after every leg, F1) marked `partial`, else
    {}. Only files written since `started`."""
    try:
        found = sorted((x for x in (run_dir / "results").glob("pow_legs_19_17-*.json") if x.stat().st_mtime >= started), key=lambda x: x.stat().st_mtime)
        if found:
            return json.loads(found[-1].read_text())
        prog = results / PROGRESS_FILE
        if prog.exists() and prog.stat().st_mtime >= started:
            d = json.loads(prog.read_text())
            return {"partial": True, "why": f"agc_live.py wrote no result (stopped or killed); this is its progress record, written after leg {d.get('written_after_leg')}",
                    "pow_legs": d.get("pow_legs") or {}}
    except (OSError, ValueError):                       # an unreadable result is a failed run, never a crash after down.sh
        pass
    return {}


def drive(a, legs: list[str]) -> int:
    if free_mb() < CFG["min_free_mb"]:
        print(f"pow_legs: only {free_mb()} MB available, the legs need {CFG['min_free_mb']}: not run", file=sys.stderr)
        return 2
    env = {**os.environ, **UP_ENV}
    threads = a.threads or max(1, (os.cpu_count() or 2) // 2)
    started = time.time()
    t0 = time.strftime("%Y-%m-%d %H:%M:%S %z")
    down = [str(HERE / "down.sh"), "--quiet"]
    subprocess.run(down, cwd=REPO, check=False)
    code, tail, p, problems, failed_step, hr = 2, "", None, [], None, None
    try:
        if not a.no_build:
            # the forge (and agc_pay) FIRST, before ten nodes hold their memory, with exactly the nodes' features: `up.sh --build` adds localnet-foundation-signer
            # to every node, so the forge's agc_node library and its network rules are the nodes'
            build = subprocess.run(["bash", "-c", f"source {HERE / 'lib.sh'} && cd {REPO / 'node'} && env $(cargo_env) cargo build --release --locked --features "
                                    f"'{FEATURES} {NODE_EXTRA_FEATURES}' -p agc_node --example agc_pow_forge --example agc_pay"], cwd=REPO, capture_output=True, text=True,
                                   timeout=CFG["up_wait_s"])
            if build.returncode != 0:
                failed_step, tail = "build", f"the forge and agc_pay did not build: {build.stderr[-600:]}"
        if failed_step is None:
            up = subprocess.run([str(HERE / "up.sh"), "--nodes", str(CFG["nodes"]), "--monero", "regtest"] + ([] if a.no_build else ["--build"]), cwd=REPO, env=env,
                                capture_output=True, text=True, timeout=CFG["up_wait_s"])
            if up.returncode != 0:
                failed_step, tail = "up.sh", f"up.sh failed: {up.stderr[-600:]}"
        if failed_step is None:
            hr = measure_hashrate(threads)
            p = plan(hashrate=hr, consts=print_constants(), legs_asked=legs, hashrate_source="measured (agc_miner --hashrate-seconds)" if hr else "stated (the measurement failed)")
            problems = plan_problems(p, allow_long=a.allow_long)
            if problems:
                failed_step, tail = "plan", "the plan is refused: " + "; ".join(problems)
        if failed_step is None:
            r = subprocess.run([sys.executable, str(HERE / "agc_live.py"), LEG, "--pow-legs", ",".join(legs), "--pow-threads", str(threads),
                                "--pow-hashrate", str(hr or CFG["hashrate_default_hs"])], cwd=REPO, env=env, capture_output=True, text=True,
                               timeout=CFG["run_timeout_h"] * 3600)
            code, tail = r.returncode, (r.stdout + r.stderr)[-2000:]
    except subprocess.TimeoutExpired as e:
        failed_step = failed_step or "timeout"
        tail = f"{Path(str(e.cmd[0] if isinstance(e.cmd, (list, tuple)) else e.cmd)).name} did not finish within {e.timeout} s"
    except Exception as e:  # noqa: BLE001. Any error before the leg ends is the record's `invalid`, never a crash that leaves no pow_legs.json
        failed_step = failed_step or "error"
        tail = f"{type(e).__name__}: {e}"
    finally:
        subprocess.run(down, cwd=REPO, check=False)
    run_dir = Path(os.environ.get("AGC_TESTNET_RUN", REPO / "testnet" / "run"))
    doc = read_result(run_dir, RESULTS, started)
    verdict = drive_verdict(code, doc, failed_step)
    green = verdict == "green"
    out = {"leg": LEG, "story": "19.17b", "started": t0, "repo_head": git("rev-parse", "HEAD"),
           "tree_dirty": bool(git("status", "--porcelain", "--", "node", "testnet/scripts", "genesis")),      # genesis: the run reads the rise cap from its manifest
           "machine": platform.node(), "kernel": platform.release(), "legs": legs, "plan": p, "plan_problems": problems, "exit_code": code, "failed_step": failed_step,
           "verdict": verdict, "verdict_by": "agc_live.py pow-legs: its pure judges and the six liveness checks; this file copies",
           "reason": tail if verdict == "invalid" else None, "partial": partial_summary(doc, legs), "output_tail": tail, "result": doc,
           "scope": SCOPE + " DW-97 and the D-857 (d) leg close on a green record of this file and on nothing else."}
    RESULTS.mkdir(parents=True, exist_ok=True)
    (RESULTS / RESULT_FILE).write_text(json.dumps(out, indent=1, default=str) + "\n")
    legs_rec = (doc.get("pow_legs") or {}).get("legs") or {}
    for name, rec in legs_rec.items():
        print(f"pow_legs: {verdict_line(name, rec)}")
    print(f"pow_legs: {out['verdict']} (exit {code}){' (a PARTIAL record: the run was stopped)' if doc.get('partial') else ''}; {RESULTS / RESULT_FILE}")
    return 0 if green else 1


def main() -> int:
    ap = argparse.ArgumentParser(description=__doc__, formatter_class=argparse.RawDescriptionHelpFormatter)
    ap.add_argument("--plan", action="store_true", help="print the legs and their arithmetic; start nothing")
    ap.add_argument("--json", action="store_true", help="with --plan: one JSON document")
    ap.add_argument("--hashrate", type=float, default=None, help="with --plan: the hashrate to plan on (H/s), e.g. one measured by agc_miner --hashrate-seconds")
    ap.add_argument("--allow-long", action="store_true", help="run even when the plan's estimate is over the budget")
    ap.add_argument("--legs", default="A,B,C,D,E", help="the run: the legs to run, by letter or by name (E-reorg), case-insensitive (E needs a fresh network and runs its block-1 replacement first)")
    ap.add_argument("--threads", type=int, default=0, help="the run: solver threads per miner (default: half the logical CPUs)")
    ap.add_argument("--no-build", action="store_true", help="the run: build nothing (neither the nodes nor the forge); use the binaries already built (they must carry "
                    "the free-difficulty feature: up.sh refuses one without its marker, and the run refuses a missing forge)")
    a = ap.parse_args()
    try:
        legs = parse_legs(a.legs)
    except ValueError as e:
        print(f"pow_legs: {e}", file=sys.stderr)
        return 2
    p = plan(hashrate=a.hashrate, legs_asked=legs, hashrate_source="given (--hashrate)" if a.hashrate else HASHRATE_DEFAULT_SOURCE)
    bad = plan_problems(p, allow_long=True)      # the budget is judged against the MEASURED hashrate, at the run
    if bad:
        print("pow_legs: " + "; ".join(bad), file=sys.stderr)
        return 2
    if a.plan:
        print_plan(p, a.json)
        over = plan_problems(p, allow_long=a.allow_long)
        if over and not a.json:
            print("  NOTE: " + "; ".join(over))
        return 0
    return drive(a, legs)


if __name__ == "__main__":
    sys.exit(main())
