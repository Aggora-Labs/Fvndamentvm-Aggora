#!/usr/bin/env python3
"""The server run of the private network, unattended: one command, one record.

  python3 testnet/scripts/testnet_rehearsal.py                 build, ten nodes with TestNet's settings, ten blocks, one tip, status, report, restart,
                                                               the refusals of the LocalNet-only drivers, a clean stop
  python3 testnet/scripts/testnet_rehearsal.py --deep-split    the other run, on LocalNet: a split past the rewind limit, and whether the losing nodes say `stuck`
  options: --no-build (use the binaries there are), --record FILE

The record is JSON with one verdict a check: "passed", "failed" or "not run". A check that needs one that did not pass is "not run". Exit status: 0 the run
passed, 1 a check failed or the run was stopped, 2 nothing was started (the machine is busy or too small). Whatever happens, what this command started is stopped.

The deep split is on LocalNet because the losing side must mine more than 1,440 blocks: at LocalNet's difficulty of 1 that takes minutes, at TestNet's
floor about two days. The limit itself is the same on every network. No validity rule and no constant is read from here or changed.
"""
from __future__ import annotations

import argparse
import json
import os
import re
import shutil
import signal
import subprocess
import sys
import time
from pathlib import Path

HERE = Path(__file__).resolve().parent
REPO = HERE.parents[1]
sys.path.insert(0, str(HERE))
import agcnet  # noqa: E402

SESSION = os.environ.get("AGC_TESTNET_SESSION", agcnet.SESSION_DEFAULT)      # read before the next import, which changes it
import two_host_session as TH  # noqa: E402

CFG = {"nodes": 10, "blocks": 10, "neighbours": 4,
       "min_total_gb": 16, "min_disk_gb": 15,      # decimal GB, as machines are sold: a "16 GB" machine shows about 16.1
       "need_free_mb": 8000,      # ten nodes, monerod and a fast miner are about 7.4 GB (docs/operations/private-testnet.md 7o)
       "stuck_wait_s": 600, "grace_s": 60}
OURS = ("agc_node", "agc_miner", "monerod")
PASSED, FAILED, NOT_RUN = "passed", "failed", "not run"
# What the LocalNet-only drivers must say on a TestNet network.
REFUSAL = ("LocalNet only", "Nothing was run")


class Bad(Exception):
    """A check that did not hold."""


class Skip(Exception):
    """A check that could not be made, so it has no verdict."""


# ---------------------------------------------------------------------------------------------------------------------------------------------
# the machine
# ---------------------------------------------------------------------------------------------------------------------------------------------
def probe() -> dict:
    """This machine before anything is started. It only reads."""
    procs, mine = TH.read_processes()
    meminfo = dict(re.findall(r"^(MemTotal|MemAvailable):\s+(\d+) kB", Path("/proc/meminfo").read_text(), re.M))
    return {"cores": os.cpu_count() or 1, "load1": os.getloadavg()[0], "mem_total_gb": int(meminfo["MemTotal"]) * 1024 / 1e9,
            "mem_available_mb": int(meminfo["MemAvailable"]) // 1024, "disk_free_gb": shutil.disk_usage(REPO).free / 1e9,
            "busy": TH.busy_processes(procs, mine), "sessions": TH.tmux_sessions()}


PAY_TOOL = REPO / "node" / "target" / "release" / "examples" / "agc_pay"


def child_env() -> dict:
    """What every script of the run gets: the state directory and session this program itself reads. The import of two_host_session loads
    hostile_serve, which points both variables at a network of its own."""
    return {**os.environ, "AGC_TESTNET_RUN": str(agcnet.RUN), "AGC_TESTNET_SESSION": SESSION}


def not_ready(s: dict) -> list[str]:
    """Why nothing may be started here (empty: it may)."""
    bad = TH.busy_problems("this machine", s, CFG["need_free_mb"], TH.CFG["start_load_share"])
    if s["mem_total_gb"] < CFG["min_total_gb"]:
        bad.append(f"this machine has {s['mem_total_gb']:.1f} GB of memory, {CFG['min_total_gb']} GB are needed")
    if s["disk_free_gb"] < CFG["min_disk_gb"]:
        bad.append(f"this machine has {s['disk_free_gb']:.1f} GB of disk free, {CFG['min_disk_gb']} GB are needed")
    return bad


def left_over(base_port: int) -> list[str]:
    """What is still there after the stop: processes, tmux sessions, listening ports of the plan."""
    procs, mine = TH.read_processes()
    left = [p for p in TH.busy_processes(procs, mine) if p.split()[0] in OURS]
    left += [f"tmux session {s}" for s in TH.tmux_sessions() if s.startswith(TH.BUSY_SESSION_PREFIXES)]
    ports = [base_port, base_port + 1, base_port + 2] + [base_port + 100 + 10 * i + k for i in range(CFG["nodes"]) for k in range(3)]
    return left + [f"port {p} is still listening" for p in ports if agcnet.port_listening(p)]


# ---------------------------------------------------------------------------------------------------------------------------------------------
# judges: each takes what a driver left and raises Bad when it does not show what the check says
# ---------------------------------------------------------------------------------------------------------------------------------------------
def judge_start(record: dict, network: str) -> str:
    got = (record.get("network"), record.get("nodes"), len(record.get("node", [])))
    if got != (network, CFG["nodes"], CFG["nodes"]):
        raise Bad(f"testnet.json says network {got[0]!r}, {got[1]} nodes, {got[2]} listed: wanted {network}, {CFG['nodes']}")
    return f"{CFG['nodes']} nodes on {network}, all reached Listening"


def judge_one_tip(res: dict) -> str:
    nodes, tip, compared = res.get("nodes"), res.get("tip_height", 0), res.get("headers_compared")
    if nodes != CFG["nodes"] or tip < CFG["blocks"] or compared != CFG["nodes"] * (tip + 1):
        raise Bad(f"{nodes} nodes, tip height {tip}, {compared} headers compared: wanted {CFG['nodes']} nodes, at least {CFG['blocks']} blocks, every height on every node")
    return f"one hash at every height 0..{tip} on {nodes} nodes"


def judge_status(text: str) -> str:
    rows = re.findall(r"^node +(\d+) +height +(\d+) +tip ([0-9a-f]{16})", text, re.M)
    if sorted(int(r[0]) for r in rows) != list(range(CFG["nodes"])):
        raise Bad(f"status.sh showed a tip for {len(rows)} of {CFG['nodes']} nodes")
    if len({r[2] for r in rows}) != 1 or min(int(r[1]) for r in rows) < CFG["blocks"]:
        raise Bad("status.sh shows different tips, or a node below the mined height")
    if not re.search(r"^monerod +height", text, re.M):
        raise Bad("status.sh did not show monerod")
    return f"ten lines at height {rows[0][1]} and monerod's"


def judge_links(res: dict) -> str:
    """The links the nodes' own shells show: only the pinned neighbours, every node linked, all in one piece."""
    n = CFG["nodes"]
    edges = [tuple(e) for e in res.get("topology", {}).get("edges", [])]
    far = [e for e in edges if min((e[0] - e[1]) % n, (e[1] - e[0]) % n) > CFG["neighbours"]]
    if far:
        raise Bad(f"links between nodes that are not pinned neighbours: {far}")
    reached, grown = {0}, True
    while grown:
        more = {b for a, b in edges if a in reached} | {a for a, b in edges if b in reached}
        grown = not more <= reached
        reached |= more
    if reached != set(range(n)):
        raise Bad(f"the links do not join all nodes: {sorted(set(range(n)) - reached)} are cut off from node 0")
    return f"{len(edges)} links, all between pinned neighbours, joining all {n} nodes"


def judge_restart(res: dict) -> str:
    if res.get("network") != "testnet" or res.get("blocks_missed", 0) < 1 or res.get("final_height", 0) < CFG["blocks"] + res.get("blocks_missed", 0):
        raise Bad(f"the restart record shows no missed blocks on testnet: {res}")
    return f"node {res.get('victim')} was killed, missed {res['blocks_missed']} blocks and came back to height {res['final_height']}"


def judge_refusal(name: str, code: int, text: str) -> None:
    if code == 0 or not all(words in text for words in REFUSAL):
        raise Bad(f"{name} did not refuse the TestNet network (exit {code}): {text.strip()[-300:]}")


def judge_stuck(res: dict) -> str:
    """The losing half of the deep split, from the partition leg's record. No observation is no verdict."""
    past = res.get("partition_heal", {}).get("past_cap", {})
    if "every_losing_node_stuck" not in past:
        raise Skip("the leg ended before it watched the losing nodes")
    stuck, half = past.get("stuck", {}), CFG["nodes"] // 2
    if past.get("losing_blocks", 0) <= past.get("max_rewind_depth", 1 << 62):
        raise Bad(f"the split was not past the limit: {past.get('losing_blocks')} blocks, limit {past.get('max_rewind_depth')}")
    if past["every_losing_node_stuck"] is not True or len(stuck) != half:
        raise Bad(f"{len(stuck)} of {half} losing nodes reported stuck within {past.get('observed_s')} s; health at the end: {past.get('health_at_end')}")
    return (f"all {half} losing nodes reported stuck, the last {max(s['seconds_after_heal'] for s in stuck.values())} s after the heal "
            f"({past['losing_blocks']} against {past['winning_blocks']} blocks, limit {past['max_rewind_depth']})")


def judge_recovered(res: dict) -> str:
    if res.get("verdict") != "PASS":
        raise Bad(f"the leg's own verdict: {res.get('verdict')}")
    ways = sorted({r.get("path", "--repair-agc-state") for r in res["partition_heal"]["past_cap"]["recovery"].values()})
    return f"every losing node reached the winning tip ({'; '.join(ways)}); liveness checks: {res.get('liveness_verdict')}"


def awards_not_run() -> str:
    """Why no city payment is made on TestNet, read from the tree."""
    keys = REPO / "Resources"
    placeholder = (keys / "city-signing-keys-testnet.bin").read_bytes() == (keys / "city-signing-keys.bin").read_bytes()
    if placeholder:
        return "TestNet's city keys are still the placeholder (a byte copy of MainNet's): nobody holds a key, so no award can be signed"
    return "TestNet has its own city keys now, but no driver signs a TestNet award yet"


# ---------------------------------------------------------------------------------------------------------------------------------------------
# the run
# ---------------------------------------------------------------------------------------------------------------------------------------------
class Run:
    def __init__(self, run_dir: Path, env: dict) -> None:
        self.run_dir, self.env = run_dir, env
        self.logs = run_dir / "rehearsal"
        self.checks: list[dict] = []
        self.results: dict = {}
        self.now: str = ""

    def command(self, argv: list, timeout: float) -> tuple[int, str]:
        """(exit status, output). Into a file, in a process group of its own, so that a step that hangs is ended with everything it started."""
        self.logs.mkdir(parents=True, exist_ok=True)
        log = self.logs / f"{self.now}.log"
        with open(log, "a") as out:
            at = out.tell()
            proc = subprocess.Popen([str(a) for a in argv], cwd=REPO, env=self.env, stdin=subprocess.DEVNULL, stdout=out, stderr=subprocess.STDOUT,
                                    start_new_session=True)
            try:
                code = proc.wait(timeout=timeout)
            except subprocess.TimeoutExpired:
                raise Bad(f"{Path(str(argv[0])).name} did not end within {timeout:.0f} s (log {log})") from None
            finally:
                if proc.poll() is None:
                    self.end(proc)
        with open(log, errors="replace") as f:
            f.seek(at)
            return code, f.read()

    @staticmethod
    def end(proc: subprocess.Popen) -> None:
        for sig in (signal.SIGTERM, signal.SIGKILL):      # SIGTERM first: the drivers undo their partition or kill on it
            try:
                os.killpg(proc.pid, sig)
                proc.wait(timeout=CFG["grace_s"])
                return
            except (ProcessLookupError, subprocess.TimeoutExpired):
                continue

    def must(self, argv: list, timeout: float) -> str:
        code, text = self.command(argv, timeout)
        if code != 0:
            raise Bad(f"{Path(str(argv[0])).name} ended with status {code}: {text.strip()[-600:]}")
        return text

    def newest(self, prefix: str, since: float) -> dict:
        found = sorted((p for p in (self.run_dir / "results").glob(f"{prefix}-*.json") if p.stat().st_mtime >= since), key=lambda p: p.stat().st_mtime)
        if not found:
            raise Bad(f"the driver wrote no {prefix} result")
        self.results[prefix] = json.loads(found[-1].read_text())
        return self.results[prefix]

    def check(self, name: str, fn, needs: tuple = ()) -> None:
        row = {"name": name, "verdict": NOT_RUN, "why": "", "seconds": 0.0}
        self.checks.append(row)
        self.now = name
        missing = [n for n in needs if self.verdict(n) != PASSED]
        if missing:
            row["why"] = f"needs {', '.join(missing)}"
            return
        agcnet.say(f"check {name}")
        t0 = time.monotonic()
        try:
            row["verdict"], row["why"] = PASSED, fn() or ""
        except Skip as e:
            row["verdict"], row["why"] = NOT_RUN, str(e)
        except Bad as e:
            row["verdict"], row["why"] = FAILED, str(e)
        except KeyboardInterrupt:
            row["verdict"], row["why"] = NOT_RUN, "the run was stopped by a signal here"
            raise
        except Exception as e:  # noqa: BLE001 - a result file nobody foresaw is a failed check with a reason, never a lost record
            row["verdict"], row["why"] = FAILED, f"{type(e).__name__}: {e}"
        finally:
            row["seconds"] = round(time.monotonic() - t0, 1)
        agcnet.say(f"check {name}: {row['verdict']}: {row['why'][:300]}")

    def verdict(self, name: str) -> str:
        return next((c["verdict"] for c in self.checks if c["name"] == name), NOT_RUN)


def script(name: str) -> list:
    return [sys.executable, HERE / name] if name.endswith(".py") else ["bash", HERE / name]


def start(run: Run, network: str, build: bool) -> str:
    argv = script("up.sh") + ["--nodes", CFG["nodes"], "--network", network] + (["--build"] if build else [])
    run.must(argv, 3 * 3600)
    record = json.loads((run.run_dir / "testnet.json").read_text())
    run.results["build"] = record.get("build")
    run.results["base_port"] = record.get("base_port")
    return judge_start(record, network)


def testnet_leg(run: Run, build: bool) -> None:
    since = time.time()

    def mine() -> str:
        text = run.must(script("mine.sh") + ["--blocks", CFG["blocks"]], 4 * 3600)
        if f"PASS: {CFG['blocks']} blocks mined" not in text:
            raise Bad("mine.sh ended without its PASS line")
        run.results["mining"] = re.findall(r"^\[[\d:]+\] ((?:miner:|block ).*)$", text, re.M)
        return f"{CFG['blocks']} blocks mined"

    def one_tip() -> str:
        run.must(script("assert_single_tip.sh") + ["--no-mine"], 1800)
        return judge_one_tip(run.newest("single_tip", since))

    def report() -> str:
        run.must(script("report.sh"), 900)
        return judge_links(run.newest("report", since))

    def restart() -> str:
        run.must(script("restart_node.sh"), 3 * 3600)
        return judge_restart(run.newest("restart", since))

    def refusals() -> str:
        drivers = {"agc_live.py mechanism3": script("agc_live.py") + ["mechanism3"], "term_boundary_e2e.sh": script("term_boundary_e2e.sh"),
                   "rekey_drill.sh": script("rekey_drill.sh")}
        for name, argv in drivers.items():
            judge_refusal(name, *run.command(argv, 300))
        return f"refused by name: {', '.join(drivers)}"

    run.check("start", lambda: start(run, "testnet", build))
    run.check("ten_blocks", mine, needs=("start",))
    run.check("one_tip", one_tip, needs=("ten_blocks",))
    run.check("status", lambda: judge_status(run.must(script("status.sh"), 300)), needs=("ten_blocks",))
    run.check("links", report, needs=("ten_blocks",))
    run.check("restart", restart, needs=("one_tip",))
    run.check("localnet_drivers_refuse", refusals, needs=("start",))

    def awards() -> str:
        raise Skip(awards_not_run())

    run.check("awards", awards)


def deep_split_leg(run: Run, build: bool) -> None:
    since = time.time()

    def split() -> str:
        code, text = run.command(script("agc_live.py") + ["partition-heal", "--past-cap", "--stuck-timeout", CFG["stuck_wait_s"]], 5400)
        res = run.newest("agc_live_2_6h", since)
        past = res.get("partition_heal", {})
        if "diverged" not in past:
            raise Bad(f"the halves never diverged (exit {code}): {res.get('verdict')}")
        return f"the halves diverged at heights {past['diverged']['a']['height']} and {past['diverged']['b']['height']}"

    def from_leg(judge) -> str:
        if "agc_live_2_6h" not in run.results:
            raise Skip("the split left no record")
        return judge(run.results["agc_live_2_6h"])

    def start_with_the_payment_tool() -> str:
        # The leg ends with a payment, half an hour after the start: without the tool it must not start.
        if build:
            run.env["AGC_CARGO_FLAGS"] = f"{run.env.get('AGC_CARGO_FLAGS', '')} --examples".strip()
        elif not PAY_TOOL.exists():
            raise Bad(f"{PAY_TOOL} is missing: run without --no-build")
        return start(run, "localnet", build)

    run.check("start", start_with_the_payment_tool)
    run.check("split_past_the_limit", split, needs=("start",))
    run.check("losers_say_stuck", lambda: from_leg(judge_stuck), needs=("start",))
    run.check("losers_recovered", lambda: from_leg(judge_recovered), needs=("split_past_the_limit",))


def stop(run: Run) -> None:
    def down() -> str:
        run.must(script("down.sh"), 600)
        return "down.sh ended"

    def nothing_left() -> str:
        left = left_over(run.results.get("base_port") or 28100)
        if left:
            raise Bad("; ".join(left))
        return "no network process, tmux session or listening port of the plan"

    run.check("stop", down)
    run.check("nothing_left", nothing_left)


def overall(checks: list[dict], stopped: bool) -> str:
    if any(c["verdict"] == FAILED for c in checks):
        return FAILED
    # `awards` cannot run yet and says why; any other check without a verdict keeps the run from passing.
    return NOT_RUN if stopped or any(c["verdict"] == NOT_RUN and c["name"] != "awards" for c in checks) else PASSED


def write(path: Path, record: dict) -> None:
    text = json.dumps(record, indent=1, default=str)
    for real, short in ((str(REPO), "."), (str(Path.home()), "~")):      # a record is published: no user name in it
        text = text.replace(real, short)
    path.parent.mkdir(parents=True, exist_ok=True)
    path.write_text(text + "\n")


def git(*args: str) -> str:
    return subprocess.run(["git", "-C", str(REPO), *args], capture_output=True, text=True, check=False).stdout.strip()


def main(argv: list | None = None) -> int:
    ap = argparse.ArgumentParser(description=__doc__, formatter_class=argparse.RawDescriptionHelpFormatter)
    ap.add_argument("--deep-split", action="store_true", help="the split past the rewind limit, on LocalNet, instead of the TestNet run")
    ap.add_argument("--no-build", action="store_true", help="use the binaries already built (TestNet takes a release build only)")
    ap.add_argument("--record", type=Path, help="where the JSON record goes (default testnet/results/story-26-8/)")
    a = ap.parse_args(argv)
    leg = "deep_split" if a.deep_split else "ten_nodes"
    path = a.record or REPO / "testnet" / "results" / "story-26-8" / f"{leg}-{time.strftime('%Y%m%dT%H%M%S')}.json"
    machine = probe()
    record = {"leg": leg, "verdict": NOT_RUN, "started": time.strftime("%F %T %z"), "repo_head": git("rev-parse", "HEAD"),
              "tree_dirty": bool(git("status", "--porcelain", "--", "node", "testnet/scripts")),
              "machine": {k: machine[k] for k in ("cores", "mem_total_gb", "mem_available_mb", "disk_free_gb", "load1")},
              "scope": "One machine, one operator, loopback: agreement, never propagation. [CANDIDATE]."}
    why = not_ready(machine)
    if why:
        write(path, {**record, "why": why, "checks": []})
        print(f"testnet_rehearsal: not run, nothing was started: {'; '.join(why)}\nrecord: {path}", file=sys.stderr)
        return 2
    env = child_env()
    if machine["mem_total_gb"] < 20:
        env.setdefault("CARGO_BUILD_JOBS", "4")
    run = Run(agcnet.RUN, env)

    def interrupt(signum, frame):
        raise KeyboardInterrupt

    for sig in (signal.SIGTERM, signal.SIGHUP):
        if signal.getsignal(sig) != signal.SIG_IGN:      # under nohup SIGHUP stays ignored
            signal.signal(sig, interrupt)
    stopped = False
    try:
        (deep_split_leg if a.deep_split else testnet_leg)(run, not a.no_build)
    except KeyboardInterrupt:
        stopped = True
    finally:
        agcnet.shield_cleanup()
        stop(run)
        record.update(verdict=overall(run.checks, stopped), finished=time.strftime("%F %T %z"), checks=run.checks, results=run.results)
        write(path, record)
    print(f"testnet_rehearsal: {record['verdict']}\n" + "".join(f"  {c['verdict']:8s} {c['name']}: {c['why'][:200]}\n" for c in run.checks) + f"record: {path}")
    return 0 if record["verdict"] == PASSED else 1


if __name__ == "__main__":
    sys.exit(main())
