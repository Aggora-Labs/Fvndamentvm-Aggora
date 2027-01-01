#!/usr/bin/env python3
"""The long rehearsal before a public testnet: one unattended command, a sample every minute, and a judge (docs/operations/long-rehearsal.md).

  python3 testnet/scripts/long_rehearsal.py                          48 hours: ten nodes on TestNet's settings, one miner, a one-hour stall of Monero,
                                                                     a new Monero seed, two windows for a second miner
  python3 testnet/scripts/long_rehearsal.py --short                  three hours, the same script and judge with the short form's limits
  python3 testnet/scripts/long_rehearsal.py --short --plant KIND     the same with a fault put in (stop-node, split, stall-miner) the judge must catch
  python3 testnet/scripts/long_rehearsal.py --resume                 go on after this tool was stopped and the network was left up
  python3 testnet/scripts/long_rehearsal.py --stop                   end a run that was left up: stop the network and judge what was sampled
  options: --no-build (use the binaries there are), --threads N (the miner's; default: chosen so that it stays near the floor), --record FILE

The limits are in `long_limits.json`, fixed before the run, and `long_judge.py` judges the samples file: it can be run again later. Exit status: 0 passed,
1 failed, 2 nothing was started, 3 not measured. With --plant: 0 the judge caught the fault, 1 it did not.

Ctrl-C and SIGTERM end the run and stop everything that was started. SIGHUP is ignored. SIGUSR1 leaves the network up and ends only this tool, as a kill
does: `--resume` then goes on. No validity rule and no constant is changed. [CANDIDATE]
"""
from __future__ import annotations

import argparse
import concurrent.futures as cf
import fcntl
import gzip
import hashlib
import json
import os
import re
import shlex
import shutil
import signal
import subprocess
import sys
import tempfile
import time
from pathlib import Path

HERE = Path(__file__).resolve().parent
sys.path.insert(0, str(HERE))
import testnet_rehearsal as R  # noqa: E402  (first: it reads the session name before anything changes it)
import agcnet  # noqa: E402
import drop_counts as DC  # noqa: E402
import liveness as LV  # noqa: E402
import long_judge as J  # noqa: E402
import netcfg  # noqa: E402

CFG = {"nodes": 10, "fewer_nodes": 5, "miner_node": 0, "join_node": 5, "plant_node": 9, "relay_port_offset": 3, "tick_s": 5, "sample_s": 60, "cut_wait_s": 60,
       "blocks": 1_000_000_000,      # the miner is stopped by the run, never by a count
       "push_chunk": 200, "push_most": 4_000, "reread": 12, "read_chunk": 128,
       "flag_margin_s": 60}          # the plan ends a stall; the flag's own end is for a tool that is gone, and must not come first
HOUR, MINUTE = 3600, 60
# Seconds from the start. The stalls are the length the limits ask for (test_long_rehearsal.py holds them to it).
PLANS = {"long": {"stall": [6 * HOUR, 7 * HOUR], "push": 7.5 * HOUR, "windows": [[12 * HOUR, 16 * HOUR], [30 * HOUR, 34 * HOUR]]},
         "short": {"stall": [10 * MINUTE, 30 * MINUTE], "push": 41 * MINUTE, "windows": [[45 * MINUTE, 70 * MINUTE]]}}
PLANTS = {"stop-node": [100 * MINUTE], "split": [100 * MINUTE, 120 * MINUTE], "stall-miner": [100 * MINUTE, 125 * MINUTE]}
SOLVED = re.compile(r"height (\d+) solved: nonce \d+, difficulty \d+ \(target (\d+)\), (\d+) hashes in ([\d.]+) s")
PANIC = re.compile(r"[^\n]*(?:panicked at|Panic occurred|Panic at)[^\n]*")


class Detach(BaseException):
    """SIGUSR1: end this tool and leave the network up."""


# --------------------------------------------------------------------------------------------------------------
# the plan of a run
# --------------------------------------------------------------------------------------------------------------
def plan_of(form: str, plant: str | None = None) -> list[dict]:
    p = PLANS[form]
    out = [{"at": p["stall"][0], "name": "stall_begin"}, {"at": p["stall"][1], "name": "stall_end"}, {"at": p["push"], "name": "key_push"}]
    for k, (a, b) in enumerate(p["windows"], 1):
        out += [{"at": a, "name": "window_open", "window": k}, {"at": b, "name": "window_close", "window": k}]
    if plant:
        out += [{"at": at, "name": name} for at, name in zip(PLANTS[plant], ("plant", "plant_undo"))]
    return sorted(out, key=lambda a: a["at"])


def key_of(action: dict) -> tuple:
    return action["name"], action.get("window")


def due(plan: list[dict], done: set, elapsed: float) -> list[dict]:
    return [a for a in plan if a["at"] <= elapsed and key_of(a) not in done]


def pick_threads(measure, start: int, most: int, low: float, high: float) -> tuple[int, float]:
    """(threads, hashes a second): at least `low`, and under `high` if fewer threads give that. More threads are tried only when `start` gives too little."""
    threads, rate = start, measure(start)
    while rate > high and threads > 1:
        fewer = measure(threads - 1)
        if fewer < low:
            break
        threads, rate = threads - 1, fewer
    if rate < low and most > start:
        more = measure(most)
        if more > rate:
            threads, rate = most, more
    return threads, rate


# --------------------------------------------------------------------------------------------------------------
# reading the node and the miner
# --------------------------------------------------------------------------------------------------------------
def varint(v: int) -> bytes:
    out = bytearray()
    while v > 0x7F:
        out.append(v & 0x7F | 0x80)
        v >>= 7
    return bytes(out + bytes([v]))


def frame(fields: list[tuple[int, int]]) -> bytes:
    """A gRPC request of whole-number fields."""
    body = b"".join(varint(number << 3) + varint(value) for number, value in fields)
    return b"\0" + len(body).to_bytes(4, "big") + body


def grpc(addr: str, method: str, fields: list[tuple[int, int]], tries: int = 4) -> bytes:
    """One unary call with `curl`, as drop_counts.py makes it; the message of the answer."""
    status = None
    for attempt in range(tries):
        with tempfile.TemporaryDirectory() as d:
            head, body = os.path.join(d, "head"), os.path.join(d, "body")
            r = subprocess.run(["curl", "-s", "-m", "20", "--http2-prior-knowledge", "-H", "content-type: application/grpc", "-H", "te: trailers",
                                "--data-binary", "@-", "-D", head, "-o", body, f"http://{addr}/tari.rpc.BaseNode/{method}"],
                               input=frame(fields), capture_output=True)
            if r.returncode == 0 and os.path.exists(body):
                found = re.findall(r"(?im)^grpc-status:\s*(\d+)", Path(head).read_text(encoding="latin-1"))
                status = found[-1] if found else None
                data = Path(body).read_bytes()
                if status == DC.OK and len(data) >= 5:
                    return data[5:5 + int.from_bytes(data[1:5], "big")]
        if attempt + 1 < tries:
            time.sleep(0.5 * (attempt + 1))
    raise agcnet.Fail(f"{method} at {addr}: no answer (grpc status {status})")


def parse_headers(message: bytes) -> list[tuple[int, int]]:
    """(height, stamp) of each stripped header: version 2, height 8, previous hash 32, stamp 8 (node: PrunedHeader)."""
    return [(int.from_bytes(h[2:10], "little"), int.from_bytes(h[42:50], "little")) for number, h in DC._fields(message) if number == 4]


def parse_mined(message: bytes, own_pk: bytes) -> list[tuple[int, str]]:
    """(height that mined it, "server" or "other") of each matured coinbase in a public-note answer. A note's `r` is the height that mined it."""
    out = []
    for number, block in DC._fields(message):
        if number != 4:
            continue
        fields = list(DC._fields(block))
        height = next((v for n, v in fields if n == 1), 0)
        for n, note in fields:
            if n != 7:
                continue
            note_fields = dict(DC._fields(note))
            r = note_fields.get(4, b"")
            born = int.from_bytes(r, "big")
            if born >= height:
                born = int.from_bytes(r, "little")
            if 0 < born < height:
                out.append((born, "server" if note_fields.get(2) == own_pk else "other"))
    return out


def parse_counters(message: bytes) -> tuple[int, int, list[tuple[str, str]]]:
    """(cities in all, cities a page, [(demurrage_in, outflow)]) of one page."""
    total = size = 0
    cities = []
    for number, value in DC._fields(message):
        if number == 3:
            total = value
        elif number == 4:
            size = value
        elif number == 6:
            f = dict(DC._fields(value))
            cities.append((f.get(1, b"0").decode(), f.get(2, b"0").decode()))
    return total, size, cities


def parse_solves(text: str) -> list[list]:
    return [[int(h), int(target), int(hashes), float(secs)] for h, target, hashes, secs in SOLVED.findall(text)]


def ban_lines(text: str) -> list[str]:
    """Liveness check L4's own patterns, after its control that they still match the node's lines."""
    LV.l4_positive_control()
    return [hit for pattern in LV.L4_PATTERNS.values() for hit in pattern.findall(text)]


class Tail:
    """What a growing file gained since the last reading, across a rotation by size."""

    def __init__(self, offsets: dict | None = None) -> None:
        self.offsets = {k: list(v) for k, v in (offsets or {}).items()}

    def read(self, path: Path, key: str) -> str:
        try:
            st = path.stat()
        except OSError:
            return ""
        inode, at = self.offsets.get(key, [st.st_ino, 0])
        before = b""
        if inode != st.st_ino:      # rotated: the rest of the old file is beside it under another name
            for other in path.parent.glob(path.stem + "*"):
                if other.stat().st_ino == inode:
                    before = other.read_bytes()[at:]
            at = 0
        elif st.st_size < at:
            at = 0
        with open(path, "rb") as f:
            f.seek(at)
            data = f.read()
        whole = data.rfind(b"\n") + 1      # a half-written line is read next time
        self.offsets[key] = [st.st_ino, at + whole]
        return (before + data[:whole]).decode(errors="replace")


def identity(pid: int | None, program: str) -> str | None:
    """"pid:start time" of a live process of this program, else None: a restart changes it even where the pid comes round again."""
    if not pid:
        return None
    try:
        after = Path(f"/proc/{pid}/stat").read_text().rsplit(")", 1)[1].split()
        command = Path(f"/proc/{pid}/cmdline").read_bytes().replace(b"\0", b" ").decode(errors="replace")
    except (OSError, IndexError):
        return None
    return None if after[0] == "Z" or program not in command else f"{pid}:{after[19]}"


def scrub(text: str) -> str:
    """No path of this machine's user goes into a file that may be published."""
    for real, short in ((str(R.REPO), "."), (str(Path.home()), "~")):
        text = text.replace(real, short)
    return text


def tree_size(paths: list[Path], suffixes: tuple = ()) -> float:
    """MB on disk of the files under these directories (of these suffixes, if any)."""
    total = 0
    for top in paths:
        for folder, _, files in os.walk(top):
            for name in files:
                if suffixes and not name.endswith(suffixes):
                    continue
                try:
                    total += os.lstat(os.path.join(folder, name)).st_blocks * 512
                except OSError:
                    pass
    return round(total / 1e6, 2)


def boottime() -> float:
    return time.clock_gettime(getattr(time, "CLOCK_BOOTTIME", time.CLOCK_MONOTONIC))


class World:
    """Everything of a run that touches the machine: `drive` sees nothing else."""

    def __init__(self, net, folder: Path, records: list[dict] = ()) -> None:
        self.net, self.folder = net, folder
        samples = [r for r in records if r.get("kind") == "sample"]
        self.tail = Tail(samples[-1].get("offsets") if samples else None)
        self.last_tip = samples[-1].get("tip", 0) if samples else 0
        self.seen_tip, self.targets, self.hashes = 0, {}, {}
        self.push_from: str | None = None
        self.pushed = 0
        self.flag = folder / "stall.json"
        self.own_pk = bytes(31) + bytes([CFG["miner_node"] + 1])      # agc_miner's coinbase key of --miner-index

    # ---- processes ------------------------------------------------------------------------------------------
    def window_pid(self, window: str) -> int | None:
        out = agcnet.tmux(self.net, "display-message", "-p", "-t", agcnet.wtarget(self.net, window), "#{pane_pid}", check=False).strip()
        return int(out) if out.isdigit() else None

    def ident(self, window: str, program: str) -> tuple[int | None, str | None]:
        pid = self.window_pid(window)
        return pid, identity(pid, program)

    def program_sha(self, pid: int) -> str | None:
        """The hash of the program that RUNS, not of the file a build may have replaced."""
        exe = f"/proc/{pid}/exe"
        try:
            st = os.stat(exe)
            key = (st.st_dev, st.st_ino, st.st_size, st.st_mtime_ns)
            if key not in self.hashes:
                with open(exe, "rb") as f:
                    self.hashes[key] = hashlib.file_digest(f, "sha256").hexdigest() if hasattr(hashlib, "file_digest") else hashlib.sha256(f.read()).hexdigest()
            return self.hashes[key]
        except OSError:
            return None

    def process(self, window: str, program: str) -> dict:
        pid, ident = self.ident(window, program)
        out = {"id": ident}
        if ident:
            try:
                status = dict(re.findall(r"^(\w+):\s+(\d+) kB", Path(f"/proc/{pid}/status").read_text(), re.M))
                out["rss_mb"] = round((int(status.get("RssAnon", 0)) + int(status.get("VmSwap", 0))) / 1024, 2)     # memory of its own, not the files it maps
                out["fds"] = len(os.listdir(f"/proc/{pid}/fd"))
            except OSError:
                pass
        return out

    def settings(self) -> str:
        files = [agcnet.RUN / "testnet.json", agcnet.RUN / "monerod.sh", self.folder / "miner.sh", self.folder / "relay.sh"]
        for node in self.net.nodes:
            top = Path(node["dir"])
            files += [top / "start.sh", top / "testnet" / "config" / "config.toml", top / "testnet" / "config" / "base_node" / "log4rs.yml"]
        h = hashlib.sha256()
        for f in files:
            try:
                h.update(f.name.encode() + b"\0" + f.read_bytes() + b"\0")
            except OSError:
                h.update(f.name.encode() + b" missing\0")
        return h.hexdigest()

    def programs(self) -> dict:
        out = {}
        for name, window in (("agc_miner", "miner"), ("monerod", "monerod")):
            pid, ident = self.ident(window, name)
            out[name] = self.program_sha(pid) if ident else None
        return out

    # ---- one sample -----------------------------------------------------------------------------------------
    def node_row(self, i: int) -> dict:
        node = self.net.nodes[i]
        row = {"i": i, **self.process(node["window"], "agc_node"), "tip": None, "panics": [], "bans": [], "drops": None}
        logs = Path(node["dir"]) / "testnet" / "log" / "base_node"
        layer = self.tail.read(logs / "base_layer.log", f"n{i}.layer")
        others = self.tail.read(logs / "network.log", f"n{i}.network") + self.tail.read(agcnet.RUN / "logs" / f"node{i}.pane.log", f"n{i}.pane")
        row["panics"] = sorted({scrub(x.strip())[-300:] for x in PANIC.findall(layer + others)})[:20]
        row["bans"] = sorted({scrub(x.strip())[-300:] for x in ban_lines(layer)})[:20]
        if not row["id"]:
            return row
        row["program"] = self.program_sha(int(row["id"].split(":")[0]))
        tip = agcnet.tip(self.net, i)
        if tip:
            row["tip"] = [tip["height"], tip["hash"]]
        try:
            row["genesis"] = agcnet.header(self.net, i, 0)["hash"]
        except agcnet.Fail:
            pass
        try:
            reading = DC.read(f"127.0.0.1:{node['grpc']}", tries=2)
            row["drops"] = reading and reading["counts"]
        except DC.NotAllowed:
            pass
        return row

    def common_hashes(self, rows: list[dict]) -> None:
        """Each node's hash at the lowest tip among them: two chains show as two hashes, a node behind does not."""
        up = [r for r in rows if r["tip"]]
        if not up:
            return
        height = min(r["tip"][0] for r in up)
        for r in up:
            try:
                r["common"] = agcnet.header(self.net, r["i"], height)["hash"]
            except agcnet.Fail:
                pass

    def monero(self) -> dict | None:
        try:
            info = agcnet.rpc(self.net.monerod, "get_info", {}, timeout=10)["result"]
            template = agcnet.rpc(self.net.monerod, "get_block_template", {"wallet_address": self.net.xmr_addr, "reserve_size": 60}, timeout=10)["result"]
            return {"height": info["height"], "seed": template["seed_hash"]}
        except Exception:  # noqa: BLE001 - a daemon that does not answer is the reading
            return None

    def new_blocks(self, rows: list[dict]) -> tuple[list, list]:
        """Stamps and miners of the heights since the last sample, and a few before them for a reorganisation."""
        up = sorted((r for r in rows if r["tip"]), key=lambda r: (r["i"] != CFG["miner_node"], -r["tip"][0]))
        if not up:
            return [], []
        addr = f"127.0.0.1:{self.net.nodes[up[0]['i']]['grpc']}"
        tip, start = up[0]["tip"][0], max(1, self.last_tip - CFG["reread"])
        blocks, mined = [], []
        try:
            for a in range(start, tip + 1, CFG["read_chunk"]):
                b = min(tip + 1, a + CFG["read_chunk"])
                got = []
                while a + len(got) < b:      # a header answer may hold fewer than asked
                    more = parse_headers(grpc(addr, "GetAgcHeaderRange", [(1, a + len(got)), (2, b)]))
                    if not more:
                        break
                    got += more
                blocks += got
                mined += parse_mined(grpc(addr, "GetAgcPublicNotes", [(1, a), (2, b)]), self.own_pk)
            self.last_tip = tip
        except (agcnet.Fail, ValueError, IndexError) as e:
            agcnet.say(f"blocks not read this time: {e}")
        return blocks, mined

    def sample(self) -> dict:
        with cf.ThreadPoolExecutor(max_workers=self.net.n) as ex:
            rows = list(ex.map(self.node_row, range(self.net.n)))
        self.common_hashes(rows)
        blocks, mined = self.new_blocks(rows)
        errors = self.tail.read(self.folder / "miner.err", "miner.err")
        targets, self.targets = self.targets, {}
        logs = [agcnet.RUN / "logs", self.folder] + [Path(n["dir"]) / "testnet" / "log" for n in self.net.nodes]
        return {"nodes": rows, "others": {"monerod": self.process("monerod", "monerod"), "miner": self.process("miner", "agc_miner"),
                                          "relay": self.process("relay", "monero_relay.py")},
                "monero": self.monero(), "program": self.programs(), "settings": self.settings(), "limits": J.limits_sha(),
                "disk_mb": tree_size([agcnet.RUN]), "log_mb": tree_size(logs, (".log", ".err", ".out")),
                "tip": self.last_tip, "blocks": blocks, "mined": mined, "solves": parse_solves(errors), "targets": sorted(targets.items()),
                "miner_panics": sorted({scrub(x.strip())[-300:] for x in PANIC.findall(errors)})[:20], "offsets": self.tail.offsets}

    def tick(self) -> None:
        """Between samples: the target of each new block, which the miner's `--probe` names."""
        tip = agcnet.tip(self.net, CFG["miner_node"])
        if not tip or tip["height"] == self.seen_tip:
            return
        self.seen_tip = tip["height"]
        try:
            d = agcnet.miner_json([agcnet.agc_miner_bin(), "--grpc", f"http://127.0.0.1:{self.net.nodes[CFG['miner_node']]['grpc']}",
                                   "--network", "testnet", "--probe"], 20, "asking the target")
            self.targets[d["height"]] = d["target_difficulty"]
        except (agcnet.Fail, ValueError, KeyError):
            pass

    # ---- what the plan does ---------------------------------------------------------------------------------
    def instructions(self, until: float) -> str:
        node, relay = self.net.nodes[CFG["join_node"] % self.net.n]["grpc"], self.relay_port()
        end = time.strftime("%H:%M UTC", time.gmtime(until))
        return (f"A WINDOW IS OPEN until {end}: a second machine may join with a miner. Nothing fails if none does.\n"
                f"  with the same build of agc_miner, on that machine (SERVER is this server):\n"
                f"    ssh -N -L {node}:127.0.0.1:{node} -L {relay}:127.0.0.1:{relay} SERVER\n"
                f"    agc_miner --network testnet --difficulty {netcfg.testnet_min_difficulty()} --fast --miner-index 1 "
                f"--grpc http://127.0.0.1:{node} --monerod http://127.0.0.1:{relay} --xmr-addr {self.net.xmr_addr}\n"
                f"  stop it at {end}.")

    def relay_port(self) -> int:
        return self.net.cfg["base_port"] + CFG["relay_port_offset"]

    def halves(self) -> list[tuple[int, int]]:
        cut = self.net.n // 2
        return [(i, j) for i in range(cut) for j in range(cut, self.net.n)]

    def require_cut(self) -> None:
        """The planted split is real only when no link joins the halves: an accepted order shows nothing (a ban of a pinned peer does nothing)."""
        cut, deadline = self.net.n // 2, time.monotonic() + CFG["cut_wait_s"]
        while True:
            left = sorted({(min(i, c["peer"]), max(i, c["peer"])) for i in range(self.net.n) for c in agcnet.connections(self.net, i)
                           if c["peer"] is not None and (i < cut) != (c["peer"] < cut)})
            if not left:
                return
            if time.monotonic() > deadline:
                raise agcnet.Fail(f"the planted split did not part the network: links still join the halves: {left}")
            time.sleep(2)

    def act(self, action: dict, plant: str | None, lasts: float) -> bool:
        """Do one thing of the plan; True when it is done. `lasts`: how long until the plan ends it."""
        name, net = action["name"], self.net
        if name == "stall_begin":
            self.flag.write_text(json.dumps({"until": time.time() + lasts + CFG["flag_margin_s"]}))
            agcnet.say(f"Monero stands still for {lasts / 60:.0f} minutes: the daemon answers, its height does not move")
        elif name == "stall_end":
            self.flag.unlink(missing_ok=True)
            agcnet.say("Monero may move again")
        elif name == "key_push":
            now = self.monero()
            if not now:
                raise agcnet.Fail("monerod does not answer: its chain was not pushed to a new seed")
            self.push_from = self.push_from or now["seed"]
            if now["seed"] != self.push_from:
                agcnet.say(f"Monero's seed has changed, at height {now['height']}")
                return True
            if self.pushed >= CFG["push_most"]:
                raise agcnet.Fail(f"{self.pushed} Monero blocks made and the seed did not change")
            agcnet.rpc(net.monerod, "generateblocks", {"amount_of_blocks": CFG["push_chunk"], "wallet_address": net.xmr_addr}, timeout=600)
            self.pushed += CFG["push_chunk"]
            return False
        elif name == "window_open":
            text = self.instructions(time.time() + lasts)
            (self.folder / "window.txt").write_text(text + "\n")
            agcnet.say(text)
        elif name == "window_close":
            (self.folder / "window.txt").unlink(missing_ok=True)
            agcnet.say("the window is closed: stop the second miner")
        elif name == "plant" and plant == "stop-node":
            agcnet.kill_node(net, CFG["plant_node"] % net.n)
        elif name == "plant" and plant == "split":
            with cf.ThreadPoolExecutor(max_workers=net.n) as ex:
                cut = net.n // 2
                list(ex.map(lambda i: agcnet.node_cmds(net, i, [f"ban-peer {net.pk(j)} {agcnet.BAN_SECONDS}"
                                                               for j in range(net.n) if (i < cut) != (j < cut)]), range(net.n)))
            self.require_cut()
        elif name == "plant" and plant == "stall-miner":
            self.signal_miner(signal.SIGSTOP)
        elif name == "plant_undo" and plant == "split":
            agcnet.lift_bans(net)
            for i, j in self.halves():
                if min(j - i, net.n - (j - i)) <= R.CFG["neighbours"]:      # a node dials its pinned peers alone
                    agcnet.node_cmds(net, i, [f"dial-peer {net.pk(j)}"])
        elif name == "plant_undo" and plant == "stall-miner":
            self.signal_miner(signal.SIGCONT)
        if name.startswith("plant"):
            agcnet.say(f"planted fault {plant}: {'put in' if name == 'plant' else 'taken out'}")
        return True

    def signal_miner(self, sig: int) -> None:
        pid, ident = self.ident("miner", "agc_miner")
        if not ident:
            raise agcnet.Fail("the miner is not running")
        os.kill(pid, sig)

    # ---- the ends -------------------------------------------------------------------------------------------
    def start_window(self, name: str, command: str) -> None:
        script = self.folder / f"{name}.sh"
        script.write_text(f"#!/usr/bin/env bash\nexec {command}\n")
        agcnet.tmux(self.net, "new-window", "-d", "-t", f"={self.net.session}:", "-n", name, "exec bash " + shlex.quote(str(script)))

    def start_relay(self) -> None:
        self.start_window("relay", shlex.join([sys.executable, str(HERE / "monero_relay.py"), "--listen", str(self.relay_port()),
                                               "--to", self.net.monerod, "--flag", str(self.flag)]))
        deadline = time.monotonic() + 30
        while not agcnet.port_listening(self.relay_port()):
            if time.monotonic() > deadline:
                raise agcnet.Fail("the Monero relay did not start")
            time.sleep(0.5)

    def start_miner(self, solver: list[str]) -> None:
        argv = [a for a in agcnet.agc_miner_argv(self.net, CFG["miner_node"], CFG["blocks"], solver) if a != "--fail-fast"]
        argv[argv.index("--monerod") + 1] = f"http://127.0.0.1:{self.relay_port()}"
        out, err = (shlex.quote(str(self.folder / f"miner.{x}")) for x in ("out", "err"))
        self.start_window("miner", f"{shlex.join(argv)} >> {out} 2>> {err}")
        time.sleep(5)
        if not self.ident("miner", "agc_miner")[1]:
            raise agcnet.Fail(f"the miner ended at once: {scrub((self.folder / 'miner.err').read_text()[-400:])}")

    def stop_miner(self) -> None:
        """A miner that a planted fault stopped is continued first, or it never takes the signal to end."""
        for window, program in (("miner", "agc_miner"), ("relay", "monero_relay.py")):
            pid, ident = self.ident(window, program)
            if ident:
                for sig in (signal.SIGCONT, signal.SIGTERM):
                    try:
                        os.kill(pid, sig)
                    except ProcessLookupError:
                        break
        self.flag.unlink(missing_ok=True)

    def finish(self) -> dict:
        """With the miner stopped: one chain at every height on every node, and the same counters."""
        agcnet.say("the run's time is up: comparing every height and every city counter on every node")
        net, nodes = self.net, list(range(self.net.n))
        self.stop_miner()
        out: dict = {}
        try:
            agcnet.require_agreement(net, "after the miner stopped", timeout=netcfg.wait_s("testnet", 90))
            agreed = agcnet.chain_agreement(net)
            out["chain"] = {"ok": True, "tip_height": agreed["tip_height"], "why": f"one hash at every height 0..{agreed['tip_height']} on {net.n} nodes"}
        except agcnet.Fail as e:
            out["chain"] = {"ok": False, "why": scrub(str(e))[:600]}
        except Exception as e:  # noqa: BLE001 - a fault of the comparison itself is not a finding about the chains: they are not measured
            agcnet.say(f"WARNING: the chains were not compared: {scrub(f'{type(e).__name__}: {e}')}")
        try:
            out["l5"] = LV.l5_agreement(nodes, lambda ns: agcnet.tips(net, list(ns)), self.foundation, self.counters)
        except Exception as e:  # noqa: BLE001 - counters that cannot be read are not measured
            out["l5"] = {"status": LV.NOT_AVAILABLE, "detail": scrub(f"the counters were not read: {e}")[:600]}
        return out

    def foundation(self, i: int) -> dict | None:
        try:
            return agcnet.http_get_agc(self.net.nodes[i]["http"] + "/get_agc_foundation", timeout=10)
        except Exception:  # noqa: BLE001
            return None

    def counters(self, nodes: list[int]) -> dict:
        def one(i: int):
            addr, cities, page, pages = f"127.0.0.1:{self.net.nodes[i]['grpc']}", {}, 0, 1
            while page < pages:
                total, size, rows = parse_counters(grpc(addr, "GetAgcCityCounters", [(1, page)]))
                if not rows or not size:
                    raise agcnet.Fail(f"node {i}: page {page} of the city counters is empty")
                cities.update({page * size + k: row for k, row in enumerate(rows)})
                pages, page = -(-total // size), page + 1
            if len(cities) != total:
                raise agcnet.Fail(f"node {i}: {len(cities)} of {total} city counters read")
            return i, cities

        with cf.ThreadPoolExecutor(max_workers=len(nodes)) as ex:
            return dict(ex.map(one, nodes))

    # ---- the clock ------------------------------------------------------------------------------------------
    def now(self) -> tuple[float, float]:
        return time.time(), boottime()

    def sleep(self, s: float) -> None:
        time.sleep(s)


# --------------------------------------------------------------------------------------------------------------
# the run
# --------------------------------------------------------------------------------------------------------------
class Samples:
    """The append-only file of a run: one JSON record a line, on disk before the next step."""

    def __init__(self, path: Path, world) -> None:
        self.path, self.world = path, world

    def append(self, kind: str, body: dict) -> dict:
        wall, boot = self.world.now()
        record = {"kind": kind, "t": round(wall, 3), "boot": round(boot, 3), **body}
        line = (json.dumps(record, separators=(",", ":"), default=str) + "\n").encode()
        with open(self.path, "ab+") as f:
            if f.seek(0, os.SEEK_END):
                f.seek(-1, os.SEEK_END)
                if f.read(1) != b"\n":      # a kill mid-line: the next record starts its own
                    line = b"\n" + line
            f.write(line)
            f.flush()
            os.fsync(f.fileno())
        return record


def drive(world, log: Samples, meta: dict, plan: list[dict], duration: float, done: set) -> str:
    """Sample every minute and do what the plan says until the time is up. Returns why it ended."""
    next_sample = 0.0
    while True:
        elapsed = world.now()[1] - meta["boot"]
        for action in due(plan, done, elapsed):
            ends = {"stall_begin": "stall_end", "window_open": "window_close"}.get(action["name"])
            lasts = next((a["at"] - elapsed for a in plan if a["name"] == ends and a.get("window") == action.get("window")), 0.0)
            note = {"name": action["name"], "window": action.get("window"), "ok": True}
            try:
                finished = world.act(action, meta.get("plant"), max(0.0, lasts))
            except Exception as e:  # noqa: BLE001 - an action that fails is recorded; the run goes on and its check says what was not measured
                finished, note["ok"], note["why"] = True, False, scrub(f"{type(e).__name__}: {e}")[:400]
                agcnet.say(f"WARNING: {action['name']} failed: {note['why']}")
            if finished:
                done.add(key_of(action))
                log.append("event", note)
        if elapsed >= next_sample or elapsed >= duration:
            next_sample = (elapsed // CFG["sample_s"] + 1) * CFG["sample_s"]
            try:
                body = world.sample()
            except Exception as e:  # noqa: BLE001 - one reading that fails is a hole, not the end of two days
                agcnet.say(f"WARNING: no sample this minute: {type(e).__name__}: {e}")
                log.append("event", {"name": "sample_failed", "why": scrub(f"{type(e).__name__}: {e}")[:400]})
            else:
                record = log.append("sample", body)
                changed = J.void_reason(J.Seen([meta, record], {}, meta["limits"]))
                if changed:
                    return f"void: {changed}"
                if not any(r.get("id") for r in record["nodes"]):
                    return "the network is gone: no node runs"
                if record["boot"] - meta["boot"] >= duration:
                    return "complete"
        world.tick()
        world.sleep(CFG["tick_s"])


def results_dir() -> Path:
    return R.REPO / "testnet" / "results" / "long-rehearsal"


def pointer() -> Path:
    return agcnet.RUN / "long" / "unfinished"


def hold(folder: Path):
    """A lock that lives as long as this process: two tools must never drive, or stop, one run. None: another holds it."""
    f = open(folder / "lock", "w")
    try:
        fcntl.flock(f, fcntl.LOCK_EX | fcntl.LOCK_NB)
    except OSError:
        f.close()
        return None
    return f


def restarted(records: list[dict], boot: float) -> bool:
    """The clock since boot is behind the last record: the machine was started again, so the run's processes are gone."""
    return any(r.get("boot", 0) > boot for r in records)


def close(run: R.Run, world, folder: Path, ended: str, record_path: Path, header: dict) -> int:
    """Stop everything, judge what was sampled, write the record. It runs on every way out but a detach."""
    agcnet.shield_cleanup()
    if world:
        try:
            world.stop_miner()
        except Exception as e:  # noqa: BLE001 - down.sh ends the session and everything in it
            agcnet.say(f"WARNING: could not stop the miner on its own: {e}")
    run.check("stop", lambda: run.must(R.script("down.sh"), 600) and "down.sh ended")

    def nothing_left() -> str:
        left = R.left_over(run.results.get("base_port") or 28100)
        port = (run.results.get("base_port") or 28100) + CFG["relay_port_offset"]
        if agcnet.port_listening(port):
            left.append(f"port {port} is still listening")
        if left:
            raise R.Bad("; ".join(left))
        return "no network process, tmux session or listening port of the plan"

    run.check("nothing_left", nothing_left)
    samples = folder / "samples.jsonl"
    record = {**header, "ended": ended, "finished": time.strftime("%F %T %z"), "verdict": J.NOT_MEASURED, "cleanup": run.checks}
    records = J.read_samples(samples) if samples.exists() else []
    meta = next((r for r in records if r.get("kind") == "meta"), None)
    if meta:
        report = J.judge(records, J.load_limits(meta["form"]), J.limits_sha())
        record.update(verdict=report["verdict"], report=report)
        record_path.parent.mkdir(parents=True, exist_ok=True)
        packed = record_path.with_suffix(".samples.jsonl.gz")
        with open(samples, "rb") as source, gzip.open(packed, "wb") as out:
            shutil.copyfileobj(source, out)
        record["samples"] = packed.name
        print(J.text_of(report))
    R.write(record_path, record)
    pointer().unlink(missing_ok=True)
    print(f"long_rehearsal: {record['verdict']} ({ended})\nrecord: {record_path}\nsamples: {samples}")
    if meta and meta.get("plant"):
        return 0 if record["report"]["plant_caught"] else 1
    return {J.PASSED: 0, J.FAILED: 1}.get(record["verdict"], 3)


def start_network(run: R.Run, nodes: int, build: bool, plant: str | None = None):
    run.now = f"up-{nodes}"
    argv = R.script("up.sh") + ["--nodes", nodes, "--network", "testnet", "--monero", "regtest"] + (["--build"] if build else [])
    if plant == "split":      # a node never bans a pinned peer, so bans cannot part a network of pinned neighbours
        argv.append("--seeds-not-pins")
    run.must(argv, 3 * HOUR)
    net = agcnet.Net(any_network=True)
    run.results["base_port"] = net.cfg["base_port"]
    return net


def measured(net, threads: int) -> float:
    return agcnet.measure_rate(net, agcnet.choose_solver(threads))[0]


def prepare(run: R.Run, folder: Path, a: argparse.Namespace, limits: dict):
    """The network, the miner and the first record of the samples file."""
    nodes, why = CFG["nodes"], ""
    net = start_network(run, nodes, not a.no_build, a.plant)

    def choose(net) -> tuple[int, float]:
        if a.threads:
            return a.threads, measured(net, a.threads)
        return pick_threads(lambda n: measured(net, n), netcfg.default_threads(), os.cpu_count() or 1,
                            limits["miner_min_hps"], limits["miner_aim_max_hps"])

    threads, rate = choose(net)
    if rate < limits["miner_min_hps"]:
        why = f"five nodes ran: beside ten the miner made {rate:.0f} H/s, under {limits['miner_min_hps']}"
        agcnet.say(why)
        run.now = "down"
        run.must(R.script("down.sh"), 600)
        nodes = CFG["fewer_nodes"]
        net = start_network(run, nodes, False, a.plant)
        threads, rate = choose(net)
    world = World(net, folder)
    world.start_relay()
    solver = agcnet.choose_solver(threads)
    world.start_miner(solver)
    node_bin = Path(agcnet.agc_miner_bin()).with_name("agc_node")
    first = world.node_row(0)
    world.tail = Tail()      # the first sample reads the logs from their start
    if not first.get("program") or not first.get("genesis"):
        raise agcnet.Fail("node 0 gave no program hash or no genesis id")
    meta = {"form": "short" if a.short else "long", "plant": a.plant, "nodes": nodes, "nodes_why": why, "threads": threads, "solver": solver,
            "rate_at_start": round(rate, 1), "floor": netcfg.testnet_min_difficulty(), "block_time_s": netcfg.block_time_s(),
            "epoch_blocks": LV.need(LV.node_constants(node_bin, "testnet"), "BLOCKS_PER_EPOCH")[0],
            "windows": len(PLANS["short" if a.short else "long"]["windows"]),
            "program": {"agc_node": first["program"], **world.programs()}, "settings": world.settings(), "limits": J.limits_sha(),
            "genesis": first["genesis"], "city_award": R.awards_not_run(), "repo_head": R.git("rev-parse", "HEAD"),
            "tree_dirty": bool(R.git("status", "--porcelain", "--", "node", "testnet/scripts"))}
    log = Samples(folder / "samples.jsonl", world)
    return world, log, log.append("meta", meta)


def schedule_text(plan: list[dict], start: float, duration: float) -> str:
    rows = [f"  {time.strftime('%a %H:%M UTC', time.gmtime(start + a['at']))}  {a['name']}{' ' + str(a['window']) if a.get('window') else ''}" for a in plan]
    return "\n".join(["the plan:"] + rows + [f"  {time.strftime('%a %H:%M UTC', time.gmtime(start + duration))}  the run ends"])


def parse(argv: list | None) -> argparse.Namespace:
    ap = argparse.ArgumentParser(description=__doc__, formatter_class=argparse.RawDescriptionHelpFormatter)
    ap.add_argument("--short", action="store_true", help="three hours, with the short form's limits")
    ap.add_argument("--plant", choices=sorted(PLANTS), help="put a fault in, which the judge must catch (with --short only)")
    ap.add_argument("--resume", action="store_true", help="go on with the unfinished run")
    ap.add_argument("--stop", action="store_true", help="stop the unfinished run and judge it")
    ap.add_argument("--no-build", action="store_true", help="use the binaries already built")
    ap.add_argument("--threads", type=int, help="the miner's threads (default: chosen by measuring)")
    ap.add_argument("--record", type=Path, help="where the JSON record goes (default testnet/results/long-rehearsal/)")
    a = ap.parse_args(argv)
    if a.plant and not a.short:
        ap.error("--plant goes with --short: a planted fault proves the judge, it is no rehearsal")
    if (a.resume or a.stop) and (a.short or a.plant or a.threads or a.no_build or (a.resume and a.stop)):
        ap.error("--resume and --stop take the unfinished run as it was: give nothing else but --record")
    return a


def main(argv: list | None = None) -> int:
    a = parse(argv)
    env = R.child_env()
    stamp = time.strftime("%Y%m%dT%H%M%S")
    header = {"leg": "long_rehearsal", "scope": "One machine, one operator, loopback: agreement, never propagation. [CANDIDATE]."}
    records: list[dict] = []
    if a.resume or a.stop:
        if not pointer().exists():
            print("long_rehearsal: there is no unfinished run", file=sys.stderr)
            return 2
        folder = Path(pointer().read_text().strip())
        lock = hold(folder)
        if not lock:
            print("long_rehearsal: the run is still being driven by another process: end it first (kill -USR1 leaves the network up)", file=sys.stderr)
            return 2
        records = J.read_samples(folder / "samples.jsonl") if (folder / "samples.jsonl").exists() else []
        meta = next((r for r in records if r.get("kind") == "meta"), None)
        record_path = a.record or results_dir() / f"{meta['form'] if meta else 'run'}-{folder.name}.json"
    else:
        machine = R.probe()
        why = R.not_ready(machine)
        if pointer().exists():
            why.append("a run is unfinished: go on with --resume, or end it with --stop")
        form = "short" if a.short else "long"
        record_path = a.record or results_dir() / f"{form}{'-' + a.plant if a.plant else ''}-{stamp}.json"
        header.update(form=form, plant=a.plant, started=time.strftime("%F %T %z"),
                      machine={k: machine[k] for k in ("cores", "mem_total_gb", "mem_available_mb", "disk_free_gb", "load1")})
        if why:
            R.write(record_path, {**header, "verdict": J.NOT_MEASURED, "why": why})
            print(f"long_rehearsal: nothing was started: {'; '.join(why)}\nrecord: {record_path}", file=sys.stderr)
            return 2
        folder = agcnet.RUN / "long" / stamp
        folder.mkdir(parents=True)
        lock = hold(folder)
        pointer().write_text(str(folder) + "\n")
        meta = None

    run = R.Run(agcnet.RUN, env)

    def interrupt(signum, frame):
        raise KeyboardInterrupt

    def detach(signum, frame):
        raise Detach

    for sig in (signal.SIGINT, signal.SIGTERM):
        signal.signal(sig, interrupt)
    signal.signal(signal.SIGUSR1, detach)
    signal.signal(signal.SIGHUP, signal.SIG_IGN)
    world, ended = None, "stopped"
    try:
        if a.resume or a.stop:
            if meta is None:
                return close(run, None, folder, "the run ended before its first record", record_path, header)
            header.update(form=meta["form"], plant=meta.get("plant"), started=time.strftime("%F %T %z", time.localtime(meta["t"])))
            try:
                net = agcnet.Net(any_network=True)
            except SystemExit as e:
                return close(run, None, folder, str(e), record_path, header)
            run.results["base_port"] = net.cfg["base_port"]
            world = World(net, folder, records)
            if a.stop or restarted(records, boottime()):
                return close(run, world, folder, "stopped with --stop" if a.stop else "the machine restarted during the run", record_path, header)
            log = Samples(folder / "samples.jsonl", world)
            log.append("event", {"name": "resume", "program": world.programs(), "settings": world.settings(), "limits": J.limits_sha()})
        else:
            limits = J.load_limits("short" if a.short else "long")
            world, log, meta = prepare(run, folder, a, limits)
        plan = plan_of(meta["form"], meta.get("plant"))
        duration = J.load_limits(meta["form"])["min_hours"] * HOUR
        done = {(e["name"], e.get("window")) for e in records if e.get("kind") == "event"}
        print(schedule_text(plan, meta["t"], duration), flush=True)
        print(f"samples: {log.path}\nleave it up and end this tool: kill -USR1 {os.getpid()}", flush=True)
        ended = drive(world, log, meta, plan, duration, done)
        if ended == "complete":
            log.append("final", world.finish())
    except Detach:
        print(f"long_rehearsal: detached, the network stays up. Go on with: python3 testnet/scripts/long_rehearsal.py --resume\nsamples: {folder / 'samples.jsonl'}")
        return 0
    except KeyboardInterrupt:
        ended = "stopped by a signal"
    except BaseException as e:      # a fault of this tool, or a start that failed: nothing is left running
        ended = scrub(f"the run could not go on: {type(e).__name__}: {e}")[:800]
        agcnet.say(ended)
    with lock:
        return close(run, world, folder, ended, record_path, header)


if __name__ == "__main__":
    sys.exit(main())
