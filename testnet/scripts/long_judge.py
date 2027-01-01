#!/usr/bin/env python3
"""The judge of the long rehearsal: a pure function over the samples of a run and the limits of `long_limits.json`.

  python3 testnet/scripts/long_judge.py SAMPLES.jsonl[.gz] [--limits FILE]      judge a run again, later, with nothing else

It reads no node, no clock and no network. Every check answers one of three words: "passed", "failed" or "not measured". What was not measured is never
a pass. The run as a whole is "failed" if a check failed; else "not measured" if the run is void or a check that must be measured was not; else "passed",
with what was not measured listed beside it. Exit status: 0 passed, 1 failed, 3 not measured. [CANDIDATE]
"""
from __future__ import annotations

import argparse
import bisect
import gzip
import hashlib
import json
import math
import statistics
import sys
from pathlib import Path

HERE = Path(__file__).resolve().parent
sys.path.insert(0, str(HERE))
import liveness as LV  # noqa: E402

LIMITS_FILE = HERE / "long_limits.json"
PASSED, FAILED, NOT_MEASURED = "passed", "failed", "not measured"
# What a planted fault must turn red.
PLANTS = {"stop-node": ["nodes_up"], "split": ["splits"], "stall-miner": ["block_gap"]}


# --------------------------------------------------------------------------------------------------------------
# reading
# --------------------------------------------------------------------------------------------------------------
def limits_sha(path: Path = LIMITS_FILE) -> str:
    return hashlib.sha256(path.read_bytes()).hexdigest()


def load_limits(form: str, path: Path = LIMITS_FILE) -> dict:
    """{name: value} of one form of the run: the common limits and the form's own. A name in both is an error: each limit stands once."""
    doc = json.loads(path.read_text())
    twice = sorted(set(doc["common"]) & set(doc[form]))
    if twice:
        raise ValueError(f"{path.name}: {twice} stand twice")
    return {name: row["value"] for part in ("common", form) for name, row in doc[part].items()}


def read_samples(path: Path) -> list[dict]:
    """The records of a samples file. A line that cannot be read (the tool was killed while writing it) is left out: the time it stood for shows
    as a hole between two samples, which `duration` measures."""
    opener = gzip.open if path.suffix == ".gz" else open
    with opener(path, "rt") as f:
        lines = f.read().split("\n")
    out = []
    for line in lines:
        try:
            out.append(json.loads(line))
        except ValueError:
            pass
    return out


# --------------------------------------------------------------------------------------------------------------
# how often chance alone breaks a limit (solve times are exponential, so a sum of n of them is Erlang)
# --------------------------------------------------------------------------------------------------------------
def erlang_over(n: int, x: float) -> float:
    """P(the sum of n exponential times of mean 1 is over x)."""
    if x <= 0:
        return 1.0
    return min(1.0, math.fsum(math.exp(-x + k * math.log(x) - math.lgamma(k + 1)) for k in range(n)))


def mean_outside(n: int, low: float, high: float) -> float:
    """P(the mean of n solve times is below `low` or above `high` times its true mean)."""
    return max(0.0, erlang_over(n, n * high) + 1.0 - erlang_over(n, n * low))


def poisson_below(k: int, mean: float) -> float:
    """P(fewer than k blocks where `mean` are expected)."""
    return min(1.0, math.fsum(math.exp(-mean + j * math.log(mean) - math.lgamma(j + 1)) for j in range(k)))


def binomial_at_most(k: int, n: int, p: float) -> float:
    """P(at most k of n blocks) for a miner that finds each block with chance p."""
    if p >= 1:
        return float(k >= n)
    return min(1.0, math.fsum(math.exp(math.lgamma(n + 1) - math.lgamma(j + 1) - math.lgamma(n - j + 1) + j * math.log(p) + (n - j) * math.log1p(-p))
                              for j in range(k + 1)))


def share_at_most(k: int, n: int, sure: float) -> float:
    """The largest share of the hash rate that finding only k of n blocks leaves likely: above it, so few blocks come with a chance under 1 - sure."""
    low, high = 0.0, 1.0
    for _ in range(50):
        mid = (low + high) / 2
        low, high = (mid, high) if binomial_at_most(k, n, mid) > 1 - sure else (low, mid)
    return high


def strong_by_chance(n: int, server_hps: float, hold_hps: float, times: float, sure: float) -> float:
    """P(n blocks read as surely `times` the rate that holds the floor) when the whole rate only just holds it, so that a difficulty on the floor is right."""
    line = server_hps / (times * hold_hps)
    most = -1
    while most + 1 < n and binomial_at_most(most + 1, n, line) <= 1 - sure:
        most += 1
    return binomial_at_most(most, n, server_hps / hold_hps) if most >= 0 else 0.0


# --------------------------------------------------------------------------------------------------------------
# the run, as the checks see it
# --------------------------------------------------------------------------------------------------------------
class Seen:
    def __init__(self, records: list[dict], limits: dict, sha: str) -> None:
        self.limits, self.sha = limits, sha
        self.meta = next(r for r in records if r.get("kind") == "meta")
        self.samples = [r for r in records if r.get("kind") == "sample"]
        self.events = [r for r in records if r.get("kind") == "event"]
        self.final = next((r for r in reversed(records) if r.get("kind") == "final"), None)
        self.timeline = [r for r in records if "t" in r and "boot" in r]
        self.n = int(self.meta["nodes"])
        self.floor = int(self.meta["floor"])
        self.block_time = float(self.meta["block_time_s"])
        self.blocks: dict[int, int] = {}          # height -> stamp; a later reading of a height replaces an earlier one (a reorganisation)
        self.mined: dict[int, str] = {}           # height -> "server" or "other", from the coinbase that matured
        self.targets: dict[int, int] = {}
        self.solves: list[tuple] = []
        for s in self.samples:
            self.blocks.update({int(h): int(v) for h, v in s.get("blocks", [])})
            self.mined.update({int(h): v for h, v in s.get("mined", [])})
            self.targets.update({int(h): int(v) for h, v in s.get("targets", [])})
            for h, target, hashes, secs in s.get("solves", []):
                self.targets[int(h)] = int(target)
                self.solves.append((int(h), int(target), float(hashes), float(secs)))

    def at(self, r: dict) -> float:
        """Seconds since the run began, on the clock that does not step."""
        return r["boot"] - self.meta["boot"]

    def span(self) -> float:
        return self.at(self.samples[-1]) if self.samples else 0.0

    def rows(self, s: dict) -> dict[int, dict]:
        return {r["i"]: r for r in s.get("nodes", [])}

    def event(self, name: str, **match) -> dict | None:
        return next((e for e in self.events if e.get("name") == name and all(e.get(k) == v for k, v in match.items())), None)

    def rate(self) -> float | None:
        """The server miner's hash rate over the blocks it solved. A solve at under half the median rate held the building of a new dataset: left out."""
        rows = [(h / s, h, s) for _, _, h, s in self.solves if s > 0 and h > 0]
        if not rows:
            return None
        median = statistics.median(r for r, _, _ in rows)
        kept = [(h, s) for r, h, s in rows if r >= median / 2]
        return sum(h for h, _ in kept) / sum(s for _, s in kept)

    def intervals(self) -> dict[int, int]:
        """Height -> the seconds its solve took: the next block's stamp less its own (a stamp is the time its template was made). The first is left out."""
        return {h: self.blocks[h + 1] - t for h, t in self.blocks.items() if h >= 2 and h + 1 in self.blocks}


def answer(verdict: str, why: str, false_alarm: float | None = None) -> dict:
    out = {"verdict": verdict, "why": why}
    if false_alarm is not None:
        out["false_alarm"] = float(f"{false_alarm:.2g}")
    return out


def judged(bad: bool, why: str, false_alarm: float | None = None) -> dict:
    return answer(FAILED if bad else PASSED, why, false_alarm)


# --------------------------------------------------------------------------------------------------------------
# the checks
# --------------------------------------------------------------------------------------------------------------
def duration(x: Seen) -> dict:
    want = x.limits["min_hours"] * 3600
    times = [0.0] + [x.at(s) for s in x.samples]
    hole = max((b - a for a, b in zip(times, times[1:])), default=0.0)
    if x.span() < want:
        return answer(NOT_MEASURED, f"watched for {x.span() / 3600:.2f} h of {x.limits['min_hours']} h")
    if hole > x.limits["max_sample_gap_s"]:
        return answer(NOT_MEASURED, f"{hole:.0f} s passed with no sample (limit {x.limits['max_sample_gap_s']} s): nobody watched that time")
    return answer(PASSED, f"{x.span() / 3600:.2f} h, {len(x.samples)} samples, no hole over {hole:.0f} s")


def nodes_up(x: Seen) -> dict:
    if not x.samples:
        return answer(NOT_MEASURED, "no sample")
    first: dict[int, str] = {}
    bad = []
    for s in x.samples:
        rows = x.rows(s)
        for i in range(x.n):
            r = rows.get(i) or {}
            if not r.get("id"):
                bad.append((x.at(s), i, "did not run"))
            elif r["id"] != first.setdefault(i, r["id"]):
                bad.append((x.at(s), i, "was another process"))
            elif not r.get("tip"):
                bad.append((x.at(s), i, "did not answer"))
    if len(bad) > x.limits["max_down_samples"]:
        at, i, what = bad[0]
        return answer(FAILED, f"node {i} {what} at {at:.0f} s; {len(bad)} such reading(s) in all, nodes {sorted({b[1] for b in bad})}")
    return answer(PASSED, f"all {x.n} nodes ran and answered at each of {len(x.samples)} samples; none was planned down")


def no_crash(x: Seen) -> dict:
    if not x.samples:
        return answer(NOT_MEASURED, "no sample")
    first: dict[str, str] = {}
    changed: dict[str, float] = {}
    panics = set()
    for s in x.samples:
        procs = {f"node {i}": (x.rows(s).get(i) or {}).get("id") for i in range(x.n)}
        procs.update({name: (s.get("others", {}).get(name) or {}).get("id") for name in ("monerod", "miner", "relay")})
        for name, ident in procs.items():
            if ident is None or ident != first.setdefault(name, ident):
                changed.setdefault(name, x.at(s))
        panics.update((r["i"], line) for r in s.get("nodes", []) for line in r.get("panics", []))
        panics.update(("miner", line) for line in s.get("miner_panics", []))
    why = []
    if len(changed) > x.limits["max_restarts"]:
        why.append("ended or restarted: " + ", ".join(f"{n} (seen at {t:.0f} s)" for n, t in sorted(changed.items())))
    if len(panics) > x.limits["max_panics"]:
        who, line = sorted(panics, key=str)[0]
        why.append(f"{len(panics)} panic line(s), first of {who}: {line[:200]}")
    return judged(bool(why), "; ".join(why) or "no process ended or restarted, no panic in any log")


def one_genesis_one_program(x: Seen) -> dict:
    programs, genesis = set(), set()
    for s in x.samples:
        here_p = {r["program"] for r in s.get("nodes", []) if r.get("program")}
        here_g = {r["genesis"] for r in s.get("nodes", []) if r.get("genesis")}
        if len(here_p) > 1 or len(here_g) > 1:
            return answer(FAILED, f"at {x.at(s):.0f} s the nodes ran {len(here_p)} programs and named {len(here_g)} genesis ids")
        programs |= here_p
        genesis |= here_g
    if not programs or not genesis:
        return answer(NOT_MEASURED, "no program hash or no genesis id was read")
    return answer(PASSED, f"genesis {sorted(genesis)[0][:16]}, agc_node {sorted(programs)[0][:16]} on every node")


def void_reason(x: Seen) -> str | None:
    """A change of a program, of the settings, of the genesis or of the limits starts the run again: this one says nothing."""
    m = x.meta
    if m.get("limits") != x.sha:
        return "the limits file is not the one the run began with"
    for r in x.samples + [e for e in x.events if e.get("name") == "resume"]:
        seen = {"agc_node": [n["program"] for n in r.get("nodes", []) if n.get("program")],
                "agc_miner": [r.get("program", {}).get("agc_miner")], "monerod": [r.get("program", {}).get("monerod")]}
        for name, values in seen.items():
            if any(v and v != m["program"][name] for v in values):
                return f"{name} changed, seen at {x.at(r):.0f} s"
        for name in ("settings", "limits"):
            if r.get(name) and r[name] != m[name]:
                return f"the {name} changed, seen at {x.at(r):.0f} s"
        if any(n.get("genesis") and n["genesis"] != m["genesis"] for n in r.get("nodes", [])):
            return f"the genesis id changed, seen at {x.at(r):.0f} s"
    return None


def one_chain_at_end(x: Seen) -> dict:
    chain = (x.final or {}).get("chain")
    if not chain:
        return answer(NOT_MEASURED, "the run has no closing comparison of the chains")
    return judged(not chain["ok"], chain["why"])


def splits(x: Seen) -> dict:
    lag = x.limits["split_lag_blocks"]
    found, began, read = [], None, 0
    for s in x.samples:
        up = [r for r in s.get("nodes", []) if r.get("tip")]
        if len(up) < 2:
            continue
        read += 1
        heights = [r["tip"][0] for r in up]
        apart = max(heights) - min(heights) > lag or len({r["common"] for r in up if r.get("common")}) > 1
        if apart and began is None:
            began = x.at(s)
        elif not apart and began is not None:
            found.append(x.at(s) - began)
            began = None
    if began is not None:
        found.append(x.span() - began)
    if not read:
        return answer(NOT_MEASURED, "no sample read two nodes")
    longest = max(found, default=0.0)
    return judged(longest > x.limits["max_split_s"],
                  f"{len(found)} time(s) apart, the longest {longest:.0f} s (limit {x.limits['max_split_s']} s); a split shorter than a minute can be missed")


def floor_block_time(x: Seen) -> dict:
    """On the floor every block costs the same work, and its target was fixed before it was solved: the mean needs no correction."""
    share, least = x.limits["floor_mean_share"], x.limits["floor_min_blocks"]
    others = sorted(x.blocks[h] for h, who in x.mined.items() if who == "other" and h in x.blocks)

    def another_near(t: int) -> bool:
        k = bisect.bisect_left(others, t - x.limits["settle_s"])
        return k < len(others) and others[k] <= t + x.block_time

    times = [v for h, v in x.intervals().items() if x.targets.get(h) == x.floor and not another_near(x.blocks[h])]
    rate = x.rate()
    if len(times) < least or rate is None:
        return answer(NOT_MEASURED, f"{len(times)} blocks on the floor with the server's miner alone, {least} are needed")
    mean, want = statistics.fmean(times), x.floor / rate
    return judged(abs(mean / want - 1) > share,
                  f"{len(times)} blocks on the floor: mean {mean:.1f} s, {x.floor} / {rate:.0f} H/s = {want:.1f} s, limit {share:.0%} either way",
                  mean_outside(len(times), 1 - share, 1 + share))


def above_floor_block_time(x: Seen) -> dict:
    """The longest unbroken stretch above the floor. Single blocks above the floor would be picked for being slow: at a rate the floor nearly holds,
    the difficulty leaves it only after fast blocks."""
    times = x.intervals()
    best: list[int] = []
    run: list[int] = []
    for h in range(2, max(times, default=1) + 2):
        if h not in times or (h in x.targets and x.targets[h] <= x.floor):
            if sum(times[k] for k in run) > sum(times[k] for k in best):
                best = run
            run = []
        elif run or h in x.targets:
            run.append(h)
    low, high = x.limits["above_floor_band_s"]
    span, need = sum(times[k] for k in best), x.limits["above_floor_span_s"]
    if span < need or not best:
        return answer(NOT_MEASURED, f"the difficulty stayed above the floor for {span / 3600:.2f} h at most, {need / 3600:.2f} h are needed")
    mean = span / len(best)
    return judged(not low <= mean <= high, f"{len(best)} blocks above the floor over {span / 3600:.2f} h: mean {mean:.1f} s, limit {low} to {high} s",
                  mean_outside(len(best), low / x.block_time, high / x.block_time))


def window(x: Seen, k: int) -> dict:
    opened, closed = x.event("window_open", window=k), x.event("window_close", window=k)
    if not opened or not closed:
        return answer(NOT_MEASURED, "the run ended before this window did")
    a, b = opened["t"], closed["t"]
    inside = [h for h, t in x.blocks.items() if a <= t <= b]
    others = [h for h in inside if x.mined.get(h) == "other"]
    if not others:
        return answer(NOT_MEASURED, f"not exercised: no block by another miner among the {len(inside)} of the window")
    known = sum(1 for h in inside if h in x.mined)
    share, rate = len(others) / known, x.rate()
    came = f"another miner found {len(others)} of {known} blocks" + (f", about {rate * share / (1 - share):.0f} H/s" if rate and share < 1 else "")
    before = [x.targets[h] for h, t in x.blocks.items() if a - x.limits["baseline_s"] <= t < a and h in x.targets]
    base = statistics.median(before) if before else x.floor
    peak = max((x.targets[h] for h in inside if h in x.targets), default=0)
    if not (peak > x.floor and peak >= base * (1 + x.limits["rise_share"])):
        flat = f"{came}, and the difficulty did not rise (highest {peak}, before {base:.0f}, floor {x.floor})"
        hold, times, sure = x.floor / x.block_time, x.limits["window_strong_times"], x.limits["window_share_sure"]
        enough = min(known, sum(1 for h in inside if h in x.targets)) >= x.limits["window_min_blocks"]      # targets that were not read prove nothing
        # a miner this strong must lift a working difficulty: the rate is the low end of what the server's few blocks allow
        if rate and enough and peak <= x.floor:
            lowest = rate / share_at_most(known - len(others), known, sure)
            if lowest >= times * hold:
                return answer(FAILED, f"{flat}: it never passed the floor, although all miners made at least {lowest:.0f} H/s and {hold:.0f} H/s holds it",
                              strong_by_chance(known, rate, hold, times, sure))
        return answer(NOT_MEASURED, f"not exercised: {flat}; the {known} blocks do not show what would fail the run (it is not surely {times * hold:.0f} H/s "
                                    f"in all over {x.limits['window_min_blocks']} blocks or more). The difficulty was NOT exercised at TestNet settings")
    down = max(x.floor, base * (1 + x.limits["back_share"]))
    need = x.limits["fall_back_blocks"]
    after = [x.targets[h] for h in sorted(x.blocks) if x.blocks[h] > b and h in x.targets][:need]
    back = next((n for n, d in enumerate(after, 1) if d <= down), None)
    rose = f"{came}; the difficulty rose from {base:.0f} to {peak}"
    if back:
        return answer(PASSED, f"{rose} and was down to {after[back - 1]} {back} block(s) after the window")
    if len(after) < need:
        return answer(NOT_MEASURED, f"{rose}; the run ended {len(after)} block(s) after the window, before it came down")
    return answer(FAILED, f"{rose} and was still above {down:.0f} {need} blocks after the window")


def miner_rate(x: Seen) -> dict:
    rate, start, least = x.rate(), x.meta.get("rate_at_start"), x.limits["miner_min_hps"]
    if rate is None:
        return answer(NOT_MEASURED, "the miner solved no block that was read")
    why = (f"{rate:.0f} H/s over {len(x.solves)} solved blocks beside {x.n} nodes, {start:.0f} H/s at the start, limit {least} H/s"
           + (f"; {x.meta['nodes_why']}" if x.meta.get("nodes_why") else ""))
    return judged(min(rate, start) < least, why)


def block_gap(x: Seen) -> dict:
    limit = x.limits["block_gap_s"]
    gaps = [(x.blocks[h + 1] - t, h) for h, t in x.blocks.items() if h >= 1 and h + 1 in x.blocks]
    if not gaps:
        return answer(NOT_MEASURED, "fewer than two blocks were read")
    gaps.append((x.samples[-1]["t"] - x.blocks[max(x.blocks)], max(x.blocks)))     # a miner that stopped and never came back
    gap, h = max(gaps)
    return judged(gap > limit, f"the longest wait for a block was {gap:.0f} s, after height {h} (limit {limit} s)",
                  min(1.0, len(x.blocks) * math.exp(-limit * x.limits["miner_min_hps"] / x.floor)))


def stall_parts(x: Seen) -> tuple:
    begin, end = x.event("stall_begin"), x.event("stall_end")
    if not begin or not end:
        return begin, end, []
    return begin, end, [s for s in x.samples if x.at(begin) < x.at(s) < x.at(end)]


def top(s: dict) -> int:
    return max((r["tip"][0] for r in s.get("nodes", []) if r.get("tip")), default=0)


def monero_stall(x: Seen) -> dict:
    begin, end, inside = stall_parts(x)
    if not end or len(inside) < 2:
        return answer(NOT_MEASURED, "the run held no whole stall of Monero")
    long = x.at(end) - x.at(begin)
    if long < x.limits["stall_s"] - 60:
        return answer(NOT_MEASURED, f"the stall lasted {long:.0f} s, not {x.limits['stall_s']} s")
    if not all(s.get("monero") for s in inside):
        return answer(NOT_MEASURED, "monerod did not answer during the stall: a silent daemon is not the stall that was planned")
    heights = {s["monero"]["height"] for s in inside}
    if len(heights) != 1:
        return answer(NOT_MEASURED, f"Monero's height moved during the stall ({min(heights)} to {max(heights)}): it did not stand still")
    still = heights.pop()
    made, least = top(inside[-1]) - top(inside[0]), x.limits["stall_min_blocks"]
    chance = poisson_below(least, (x.at(inside[-1]) - x.at(inside[0])) * x.limits["miner_min_hps"] / x.floor)
    if made < least:
        return answer(FAILED, f"AGC made {made} block(s) while Monero stood still, at least {least} are wanted", chance)
    later = [s for s in x.samples if x.at(s) >= x.at(end)]
    moved = next((s for s in later if s.get("monero") and s["monero"]["height"] > still), None)
    wait = x.limits["monero_recover_s"]
    if moved and x.at(moved) - x.at(end) <= wait:
        return answer(PASSED, f"Monero answered at height {still} for {long:.0f} s, AGC made {made} blocks, Monero moved again {x.at(moved) - x.at(end):.0f} s after", chance)
    if not later or x.at(later[-1]) - x.at(end) < wait:
        return answer(NOT_MEASURED, "the run ended before Monero had its time to move again", chance)
    return answer(FAILED, f"Monero's height did not move within {wait} s after the stall", chance)


def key_change(x: Seen) -> dict:
    _, end, inside = stall_parts(x)
    held = [s["monero"] for s in inside if s.get("monero")]
    if not held:
        return answer(NOT_MEASURED, "no Monero seed was read during a stall")
    old = held[-1]["seed"]
    later = [s for s in x.samples if x.at(s) >= x.at(end)]
    new = next((s for s in later if s.get("monero") and s["monero"]["seed"] != old), None)
    if not new:
        return answer(NOT_MEASURED, "the Monero seed did not change after the stall")
    made, least = top(later[-1]) - top(new), x.limits["key_change_min_blocks"]
    if made >= least:
        return answer(PASSED, f"the seed changed {x.at(new) - x.at(end):.0f} s after the stall and AGC made {made} blocks after it")
    if x.at(later[-1]) - x.at(new) < x.limits["monero_recover_s"]:
        return answer(NOT_MEASURED, f"the run ended {made} block(s) after the seed changed")
    return answer(FAILED, f"AGC made {made} block(s) after the Monero seed changed, at least {least} are wanted")


def city_counters(x: Seen) -> dict:
    row = (x.final or {}).get("l5")
    if not row or row["status"] not in (LV.PASS, LV.FAILED):
        return answer(NOT_MEASURED, (row or {}).get("detail", "the counters were not read at the end"))
    return judged(row["status"] == LV.FAILED, row.get("detail") or f"equal on all nodes: {row.get('measured')}")


def city_award(x: Seen) -> dict:
    high = max(x.blocks, default=0)
    return answer(NOT_MEASURED, f"not run: {x.meta['city_award']}. The run reached height {high} ({high // x.meta['epoch_blocks']} epoch boundaries of {x.meta['epoch_blocks']} blocks)")


def no_ban(x: Seen) -> dict:
    if not x.samples:
        return answer(NOT_MEASURED, "no sample")
    lines = sorted({(r["i"], line) for s in x.samples for r in s.get("nodes", []) for line in r.get("bans", [])})
    why = f"{len(lines)} ban or shut-out line(s), first on node {lines[0][0]}: {lines[0][1][:200]}" if lines else "no honest peer was banned or shut out"
    return judged(len(lines) > x.limits["max_bans"], why)


def liveness_drops(x: Seen) -> dict:
    latest: dict[int, dict] = {}
    for s in x.samples:
        latest.update({r["i"]: r["drops"] for r in s.get("nodes", []) if r.get("drops") is not None})
    row = LV.l6_drops(list(range(x.n)), latest.get)
    if row["status"] == LV.NOT_AVAILABLE:
        return answer(NOT_MEASURED, "a node's drop counters were never read")
    return judged(row["status"] == LV.FAILED, row.get("detail") or "every drop counter that counts a loss is zero on every node")


def slope_per_hour(points: list[tuple[float, float]]) -> float:
    mt = statistics.fmean(t for t, _ in points)
    mv = statistics.fmean(v for _, v in points)
    under = math.fsum((t - mt) ** 2 for t, _ in points)
    return math.fsum((t - mt) * (v - mv) for t, v in points) / under * 3600 if under else 0.0


def slope(x: Seen, series: dict[str, list], name: str, unit: str) -> dict:
    limit, least = x.limits[name], x.limits["slope_min_samples"]
    short = sorted(k for k, p in series.items() if len(p) < least)
    if short or not series:
        return answer(NOT_MEASURED, f"fewer than {least} samples in the second half for {', '.join(short) or 'every series'}")
    worst, who = max((slope_per_hour(p), k) for k, p in series.items())
    return judged(worst > limit, f"the steepest is {who}: {worst:+.1f} {unit} an hour over the second half (limit {limit})")


def half(x: Seen) -> list[dict]:
    start = x.span() * x.limits["slope_from_share"]
    return [s for s in x.samples if x.at(s) >= start]


def per_process(x: Seen, key: str) -> dict[str, list]:
    out: dict[str, list] = {f"node {i}": [] for i in range(x.n)}
    out["monerod"] = []
    for s in half(x):
        rows = {f"node {r['i']}": r for r in s.get("nodes", [])}
        rows["monerod"] = s.get("others", {}).get("monerod") or {}
        for name, points in out.items():
            if rows.get(name, {}).get(key) is not None:
                points.append((x.at(s), rows[name][key]))
    return out


def whole(x: Seen, key: str) -> dict[str, list]:
    return {"the run's directory" if key == "disk_mb" else "the logs": [(x.at(s), s[key]) for s in half(x) if s.get(key) is not None]}


def clock_steps(x: Seen) -> dict:
    if len(x.timeline) < 2:
        return answer(NOT_MEASURED, "fewer than two readings of the clock")
    limit = x.limits["clock_step_s"]
    steps = [(x.at(b), (b["t"] - a["t"]) - (b["boot"] - a["boot"])) for a, b in zip(x.timeline, x.timeline[1:])]
    big = [(at, d) for at, d in steps if abs(d) > limit]
    if big:
        return answer(FAILED, f"the clock stepped {len(big)} time(s), first {big[0][1]:+.1f} s at {big[0][0]:.0f} s")
    return answer(PASSED, f"no step over {limit} s in {len(steps)} readings")


def judge(records: list[dict], limits: dict, sha: str) -> dict:
    x = Seen(records, limits, sha)
    checks = {"duration": duration, "nodes_up": nodes_up, "no_crash": no_crash, "one_genesis_one_program": one_genesis_one_program,
              "one_chain_at_end": one_chain_at_end, "splits": splits, "floor_block_time": floor_block_time,
              "above_floor_block_time": above_floor_block_time,
              **{f"window_{k}": (lambda s, k=k: window(s, k)) for k in range(1, x.meta["windows"] + 1)},
              "miner_rate": miner_rate, "block_gap": block_gap, "monero_stall": monero_stall, "key_change": key_change,
              "city_counters": city_counters, "city_award": city_award, "no_ban": no_ban, "liveness_drops": liveness_drops,
              "memory": lambda s: slope(s, per_process(s, "rss_mb"), "memory_mb_per_h", "MB"),
              "open_files": lambda s: slope(s, per_process(s, "fds"), "fds_per_h", "files"),
              "disk": lambda s: slope(s, whole(s, "disk_mb"), "disk_mb_per_h", "MB"),
              "log_size": lambda s: slope(s, whole(s, "log_mb"), "log_mb_per_h", "MB"), "clock_steps": clock_steps}
    rows = []
    for name, fn in checks.items():
        try:
            rows.append({"name": name, **fn(x)})
        except Exception as e:  # noqa: BLE001 - a reading nobody foresaw is a check that was not made, never a pass and never a lost record
            rows.append({"name": name, **answer(NOT_MEASURED, f"the judge could not read the samples: {type(e).__name__}: {e}")})
    failed = [r["name"] for r in rows if r["verdict"] == FAILED]
    unmeasured = [r["name"] for r in rows if r["verdict"] == NOT_MEASURED]
    void = void_reason(x)
    needed = [n for n in unmeasured if n not in limits["may_stay_unmeasured"]]
    if {"floor_block_time", "above_floor_block_time"} <= set(unmeasured):
        needed.append("block time (neither on the floor nor above it)")
    verdict = NOT_MEASURED if void else FAILED if failed else NOT_MEASURED if needed else PASSED
    report = {"form": x.meta["form"], "plant": x.meta.get("plant"), "verdict": verdict, "void": void, "failed": failed, "not_measured": unmeasured,
              "not_measured_that_must_be": needed, "nodes": x.n, "hours": round(x.span() / 3600, 2), "checks": rows}
    if report["plant"]:
        report["plant_caught"] = all(n in failed for n in PLANTS[report["plant"]])
        report["plant_expected"] = PLANTS[report["plant"]]
    return report


def text_of(report: dict) -> str:
    out = [f"{report['verdict']}" + (f" (void: {report['void']})" if report["void"] else "")]
    for c in report["checks"]:
        alarm = f"  [chance alone: {c['false_alarm']:.2g}]" if "false_alarm" in c else ""
        out.append(f"  {c['verdict']:12s} {c['name']}: {c['why'][:300]}{alarm}")
    if report.get("plant"):
        out.append(f"planted fault {report['plant']}: " + ("caught" if report["plant_caught"] else "NOT CAUGHT")
                   + f" (wanted red: {', '.join(report['plant_expected'])})")
    return "\n".join(out)


def main(argv: list | None = None) -> int:
    ap = argparse.ArgumentParser(description=__doc__, formatter_class=argparse.RawDescriptionHelpFormatter)
    ap.add_argument("samples", type=Path)
    ap.add_argument("--limits", type=Path, default=LIMITS_FILE)
    a = ap.parse_args(argv)
    records = read_samples(a.samples)
    form = next(r for r in records if r.get("kind") == "meta")["form"]
    report = judge(records, load_limits(form, a.limits), limits_sha(a.limits))
    print(text_of(report))
    return {PASSED: 0, FAILED: 1}.get(report["verdict"], 3)


if __name__ == "__main__":
    sys.exit(main())
