#!/usr/bin/env python3
"""Run the commands of docs/operations/test-coins.md, taken from the page, on a small private network on this machine (Story 28.4). LocalNet test tooling, `[CANDIDATE]`.

    python3 testnet/scripts/test_coins.py                 the run, with the binaries already built (see below)
    python3 testnet/scripts/test_coins.py --keep          also keep the work directory (wallets, node data, logs) after a PASS

It starts two `agc_node` on 127.0.0.1, makes the tap's wallet and an asker's wallet, funds the tap by mining and in no other way, asks once and then
again inside the limit, and stops everything it started. Results go to one JSON file (default testnet/results/story-28-4/test_coins.json). A check that
did not run is "not run", never "passed"; the verdict is PASS only if every check passed. Exit status: 0 PASS, 1 FAIL, 2 NOT RUN.

It builds nothing. It needs: `agc_node` and `agc_miner` (node/target/release), `agc-wallet` and `agc-tap` (wallet/target/release), and the pinned
prover and keys (circuits/plonk/cmd/agc_prover/install.sh puts them in ~/.agc-plonk). No monerod, no docker, no tmux.

The commands are the page's (the fenced blocks marked `<!-- coins:NAME -->`), so the page and this run cannot drift apart. What differs from a
reader's use, and only that:
  * the network names: `--network test` becomes `local`, `--network testnet` becomes `localnet`;
  * the values the page leaves open: PORT, ADDRESS, KEY and COUNT;
  * `--passphrase-stdin` on the wallet commands, so that no terminal is needed, and `--fail-fast` on the miner, so that a fault ends the run;
  * a `--wallet tap.agcw` on the page's `scan` and `list`, to look at what the tap itself holds.
The page's `build` block is not run. The two nodes are this script's own; node a takes the flag the page names, so that it serves the miner.
"""
from __future__ import annotations

import argparse
import hashlib
import json
import os
import re
import shlex
import shutil
import signal
import socket
import subprocess
import sys
import tempfile
import time
import urllib.request
from dataclasses import dataclass
from pathlib import Path

sys.path.insert(0, str(Path(__file__).resolve().parent))
import install_join as j  # noqa: E402

REPO = Path(__file__).resolve().parents[2]
PAGE = REPO / "docs" / "operations" / "test-coins.md"
RESULT = REPO / "testnet" / "results" / "story-28-4" / "test_coins.json"
BLOCKS = ("wallet", "check", "build", "tap-wallet", "mine", "pay")     # the page's blocks, in the page's order
MARKED = re.compile(r"^<!-- coins:([a-z-]+) -->\n```bash\n(.*?)^```$", re.M | re.S)
FENCE = re.compile(r"^```(\w*)$", re.M)
PROGRAMS = ("agc-wallet", "agc-tap", "agc_miner")
NETWORK_NAMES = {"test": "local", "testnet": "localnet"}
MINING_FLAG = re.compile(r"`-p (base_node\.mining_enabled=true)`")
PASSPHRASE = "throwaway-test-coins"      # for wallets that live one run; the coins are worth nothing
ACK = "I understand that losing my seed means losing my coins permanently"
TAP_WALLET = "tap.agcw"
COIN = 10**9

# What the tap may be given, and what may lie in its folder. Anything else turns `no_foundation_key` red.
TAP_ENV = ("PATH", "HOME", "LANG", "AGC_PLONK_DIR")
TAP_VALUE_FLAGS = ("--wallet", "--network", "--node", "--amount", "--every-hours", "--per-day")
# `.founder` is the wallet's record of a signed public checkpoint, not a key; its bytes are searched like any other file's.
TAP_FILES = re.compile(r"^(tap\.agcw(\.lock|\.tap|\.founder)?|outbox/((refused|abandoned)/)?[^/]+\.(agcpay|unanswered)|archive/[^/]+\.(agcpay|json))$")
SIGNERS = ("node/base_layer/core/src/chain_storage/foundation/localnet_signer.rs", "node/base_layer/core/src/consensus/localnet_checkpoint_signer.rs")

CHECKS = {
    "private_network": "two nodes on 127.0.0.1 reach the same tip",
    "funded_by_mining": "the tap held nothing, then exactly the coins of the matured blocks mined to its key; no block carried a payment or an award",
    "paid_once": "the first request: the tap says sent, exit status 0, one entry in its record",
    "exact_amount_received": "the next block carries one payment and the asker's wallet shows one note of exactly the amount",
    "second_refused": "the second request inside the limit: refused, exit status 2",
    "second_sent_nothing": "after the refusal: the same record and outbox, no payment in the next block, the asker's total unchanged",
    "no_foundation_key": "the tap ran with no Foundation key on its command line, in its folder or in its environment",
    "everything_stopped": "every process this run started is gone and its ports are closed",
}


class Fail(Exception):
    pass


@dataclass
class Done:
    rc: int
    out: str
    err: str


def say(msg: str) -> None:
    print(f"[{time.strftime('%H:%M:%S')}] {msg}", flush=True)


# ---- the page -----------------------------------------------------------------------------------------------------------------
def page_commands(text: str) -> dict[str, list[list[str]]]:
    """The page's marked blocks, each as a list of commands. Refuses a block without a marker (it would never be tested), a repeat and a wrong order."""
    found = [(m.group(1), m.group(2)) for m in MARKED.finditer(text)]
    names = [n for n, _ in found]
    if names != list(BLOCKS):
        raise Fail(f"the page's marked blocks are {names}, the run expects {list(BLOCKS)}")
    opened = FENCE.findall(text)[0::2]     # every second fence line opens a block
    if len(opened) != len(found) or any(lang != "bash" for lang in opened):
        raise Fail(f"the page has {len(opened)} fenced blocks, {len(found)} of them marked: every block must be a marked ```bash block")
    out = {}
    for name, block in found:
        if "\\\n" in block:
            raise Fail(f"block `{name}` continues a line with a backslash: keep one command a line")
        out[name] = [argv for line in block.splitlines() if (argv := shlex.split(line, comments=True))]
    return out


def fill(argv: list[str], values: dict[str, str]) -> list[str]:
    """A page command with the reader's values and the private network's names. Refuses a value the run does not have."""
    out: list[str] = []
    for i, arg in enumerate(argv):
        try:
            if i and argv[i - 1] == "--network":
                arg = NETWORK_NAMES[arg]
            elif arg in ("ADDRESS", "KEY", "COUNT"):
                arg = values[arg]
            elif arg.endswith(":PORT"):
                arg = arg[: -len("PORT")] + values["PORT"]
        except KeyError as e:
            raise Fail(f"the page's command {' '.join(argv)!r} needs {e}, which the run does not give") from None
        out.append(arg)
    return out


def mining_flag(text: str) -> str:
    m = MINING_FLAG.search(text)
    if not m:
        raise Fail("the page does not say how to make a node serve the miner (`-p base_node.mining_enabled=true`)")
    return m.group(1)


def default_amount(text: str) -> int:
    m = re.search(r"^\| `--amount AGC` \| (\d+) \|", text, re.M)
    if not m:
        raise Fail("the page's table names no default for --amount")
    return int(m.group(1))


# ---- the verdicts (pure: the unit tests plant each fault) ----------------------------------------------------------------------
def listing(out: str) -> tuple[int, str]:
    """(notes, total) of an `agc-wallet list`. Raises where it cannot be read, so that an unread list is never an empty one."""
    if re.search(r"^No coins yet\.$", out, re.M):
        return 0, "0.000000000"
    total = re.search(r"^Total: (\d+\.\d{9}) AGC$", out, re.M)
    classes = re.findall(r"^(?:Settled|Arriving) \(.*\): \d+\.\d{9} AGC in (\d+) note\(s\)\.$", out, re.M)
    if not total or len(classes) != 2:
        raise Fail(f"the wallet's list cannot be read:\n{out[-1500:]}")
    return sum(map(int, classes)), total.group(1)


def payments_in(block: dict) -> int:
    return block["payments"] + block["two_input_payments"]


Verdict = tuple[bool, str]


def verdict_of(problems: list[str], good: str) -> Verdict:
    return (False, "; ".join(problems)) if problems else (True, good)


def judge_funded(before: tuple[int, str], after: tuple[int, str], blocks: list[dict], count: int, maturity: int) -> Verdict:
    why = []
    if before[0] != 0:
        why.append(f"the tap held {before[0]} note(s), {before[1]} AGC, before anything was mined")
    if len(blocks) != count:
        why.append(f"{len(blocks)} blocks mined, {count} asked")
    carried = [b["height"] for b in blocks if payments_in(b) or b["other_list_items"]]
    if carried:
        why.append(f"blocks {carried} carried a payment, an award or another item: the coins did not come by mining alone")
    if after[0] != count - maturity or after[0] < 1:
        why.append(f"after {count} blocks the tap holds {after[0]} note(s); mining alone gives {count - maturity} (a block matures after {maturity})")
    return verdict_of(why, f"{after[0]} mined notes, {after[1]} AGC, after {count} blocks")


def judge_paid(done: Done, record: list[dict], amount: int) -> Verdict:
    why = []
    if done.rc != 0:
        why.append(f"exit status {done.rc}: {(done.err or done.out).strip()[-600:]}")
    if f"Sent {amount}.000000000 AGC of test coins." not in done.out:
        why.append(f"the tap did not say it sent {amount} AGC: {done.out.strip()[-300:]!r}")
    if [(e.get("state"), e.get("amount")) for e in record] != [("sent", amount * COIN)]:
        why.append(f"the tap's record is {[(e.get('state'), e.get('amount')) for e in record]}, not one payment sent")
    return verdict_of(why, "the tap sent it and recorded it")


def judge_received(block: dict, got: tuple[int, str], amount: int) -> Verdict:
    why = []
    if payments_in(block) != 1:
        why.append(f"the next block (height {block['height']}) carries {payments_in(block)} payments, not 1")
    if got != (1, f"{amount}.000000000"):
        why.append(f"the asker's wallet shows {got[0]} note(s), {got[1]} AGC; sent {amount}.000000000 AGC")
    return verdict_of(why, f"the asker's wallet shows one note of {got[1]} AGC")


def judge_refused(done: Done) -> Verdict:
    why = []
    if done.rc != 2:
        why.append(f"exit status {done.rc}, not 2: {(done.out + done.err).strip()[-600:]}")
    if "Refused: that address was already served" not in done.err:
        why.append(f"the tap did not say it refused the address: {done.err.strip()[-300:]!r}")
    return verdict_of(why, "refused by the limit on one address")


def judge_nothing_sent(record: tuple[list, list], outbox: tuple[list, list], block: dict, totals: tuple[tuple[int, str], tuple[int, str]]) -> Verdict:
    """Each pair is (before the second request, after it)."""
    why = []
    if record[0] != record[1]:
        why.append(f"the tap's record changed: {len(record[0])} entries, then {len(record[1])}")
    if outbox[0] != outbox[1]:
        why.append(f"the tap's outbox changed: {outbox[0]}, then {outbox[1]}")
    if payments_in(block) != 0:
        why.append(f"the next block (height {block['height']}) carries {payments_in(block)} payment(s)")
    if totals[0] != totals[1]:
        why.append(f"the asker's wallet showed {totals[0][1]} AGC, then {totals[1][1]} AGC")
    return verdict_of(why, "no payment built, recorded or mined; the asker's total is unchanged")


def foundation_markers(repo: Path = REPO) -> list[bytes]:
    """The published, worthless LocalNet seeds and labels of the Foundation and founder keys, read from the node's source, as bytes and as hex."""
    found: list[bytes] = []
    for rel in SIGNERS:
        found += [s.encode() for s in re.findall(r'^pub const LOCALNET_\w*(?:SEED\w*|SLH_LABEL)\b[^=]*=\s*\*?b"([^"]+)";', (repo / rel).read_text(), re.M)]
    if len(found) < 6:
        raise Fail(f"only {len(found)} LocalNet Foundation seeds and labels read from the node's source: the key check cannot run")
    return found + [m.hex().encode() for m in found]


def judge_no_foundation_key(runs: list[tuple[list[str], dict]], files: dict[str, bytes], markers: list[bytes]) -> Verdict:
    """`runs` holds each tap command as (arguments after the program, environment); `files` everything under the tap's folder and its HOME."""
    why = []
    if not any("pay" in argv for argv, _ in runs):
        why.append("the tap was never asked to pay, so nothing is shown")

    def holds_a_key(data: bytes) -> bool:
        return any(m in data for m in markers)

    for argv, env in runs:
        rest = list(argv)
        while rest:
            word = rest.pop(0)
            if word in TAP_VALUE_FLAGS and rest:
                value = rest.pop(0)
                if word == "--wallet" and value != TAP_WALLET:
                    why.append(f"--wallet names {value!r}, not the tap's own file")
            elif word == "pay" and len(rest) == 1:
                rest.pop(0)
            elif word not in ("--passphrase-stdin", "miner-key"):
                why.append(f"the tap's command line holds {word!r}, which the run does not expect")
        if holds_a_key(" ".join(argv).encode()):
            why.append("a Foundation key is on the tap's command line")
        extra = sorted(set(env) - set(TAP_ENV))
        if extra:
            why.append(f"the tap's environment holds {extra}")
        if holds_a_key("\n".join(f"{k}={v}" for k, v in env.items()).encode()):
            why.append("a Foundation key is in the tap's environment")
    for name, data in sorted(files.items()):
        if not TAP_FILES.match(name):
            why.append(f"the tap's folder holds {name!r}, which the run does not expect")
        if holds_a_key(data) or holds_a_key(name.encode()):
            why.append(f"a Foundation key is in {name!r}")
    return verdict_of(sorted(set(why)), f"{len(runs)} tap commands: only the expected arguments, only {', '.join(TAP_ENV)}; {len(files)} files, none unexpected, none holding a LocalNet Foundation seed")


def funding_blocks(per_epoch: int, maturity: int) -> int:
    """How many blocks fund the tap: at least three matured ones, ending mid-epoch, so that the payment's block and the one after are in one epoch and
    the coin received owes nothing yet when the asker's wallet shows it."""
    n = maturity + 3
    while n % per_epoch != per_epoch // 2 - 1:
        n += 1
    return n


# ---- processes and the private network -----------------------------------------------------------------------------------------
def free_ports(n: int) -> list[int]:
    socks = [socket.socket() for _ in range(n)]
    try:
        for s in socks:
            s.bind(("127.0.0.1", 0))
        return [s.getsockname()[1] for s in socks]
    finally:
        for s in socks:
            s.close()


def listening(port: int) -> bool:
    with socket.socket() as s:
        s.settimeout(1)
        return s.connect_ex(("127.0.0.1", port)) == 0


def group_alive(proc: subprocess.Popen) -> bool:
    proc.poll()     # reap the leader, or its group counts as alive
    try:
        os.killpg(proc.pid, 0)
        return True
    except ProcessLookupError:
        return False


def signal_group(proc: subprocess.Popen, sig: int) -> None:
    try:
        os.killpg(proc.pid, sig)
    except ProcessLookupError:
        pass


class World:
    """This machine: every process it starts is in a process group of its own, and `stop` ends each group and checks that it is gone."""

    def __init__(self, work: Path, bins: dict[str, Path], prover_dir: Path):
        self.work, self.bins, self.prover_dir = work, bins, prover_dir
        self.started: list[tuple[str, subprocess.Popen]] = []
        self.ports: list[int] = []
        self.nodes: dict[str, dict] = {}
        for d in ("tap", "tap-home", "asker", "node-home", "logs"):
            (work / d).mkdir(parents=True, exist_ok=True)

    def env(self, who: str) -> dict[str, str]:
        """Built from nothing: no variable of the caller's shell reaches a node or a wallet."""
        home = {"tap": "tap-home", "asker": "asker"}.get(who, "node-home")
        env = {"PATH": "/usr/bin:/bin", "HOME": str(self.work / home), "LANG": "C.UTF-8"}
        if who == "tap":
            env["AGC_PLONK_DIR"] = str(self.prover_dir)
        return env

    def run(self, argv: list[str], cwd: Path, env: dict, stdin: str = "", timeout: float = 600) -> Done:
        proc = subprocess.Popen(argv, cwd=cwd, env=env, stdin=subprocess.PIPE, stdout=subprocess.PIPE, stderr=subprocess.PIPE, text=True, start_new_session=True)
        self.started.append((Path(argv[0]).name, proc))
        try:
            out, err = proc.communicate(stdin, timeout=timeout)
        except subprocess.TimeoutExpired:
            signal_group(proc, signal.SIGKILL)
            proc.communicate()
            raise Fail(f"{Path(argv[0]).name} did not finish within {timeout:.0f} s") from None
        except BaseException:
            signal_group(proc, signal.SIGKILL)
            raise
        return Done(proc.returncode, out, err)

    def spawn(self, name: str, argv: list[str], env: dict) -> subprocess.Popen:
        with (self.work / "logs" / f"{name}.out").open("ab") as log:
            proc = subprocess.Popen(argv, cwd=self.work, env=env, stdin=subprocess.DEVNULL, stdout=log, stderr=subprocess.STDOUT, start_new_session=True)
        self.started.append((name, proc))
        return proc

    def constants(self) -> dict:
        r = self.run([str(self.bins["agc_node"]), "--network", "localnet", "--print-constants"], self.work, self.env("node"), timeout=120)
        if r.rc != 0:
            raise Fail(f"agc_node --print-constants exited {r.rc}: {r.err[-600:]}")
        return json.loads(r.out.strip().splitlines()[-1])

    def start_network(self, flag: str) -> dict[str, str]:
        """Two nodes on 127.0.0.1, b seeded from a. Node a takes the page's mining flag. Returns each node's gRPC port."""
        node, env = str(self.bins["agc_node"]), self.env("node")
        self.ports = free_ports(6)
        seed = None
        for i, name in enumerate(("a", "b")):
            p2p, grpc, http = self.ports[3 * i: 3 * i + 3]
            base = self.work / f"node-{name}"
            r = self.run([node, "-b", str(base), "--network", "localnet", "--init", "--non-interactive-mode"], self.work, env, timeout=600)
            identity = base / "localnet" / "config" / "base_node_id.json"
            key = identity.is_file() and re.search(r'"public_key":\s*"([0-9a-f]{64})"', identity.read_text())
            if not key:
                raise Fail(f"node {name}: --init made no identity (exit {r.rc}): {(r.err or r.out)[-800:]}")
            settings = ["base_node.p2p.transport.type=tcp", f"base_node.p2p.transport.tcp.listener_address=/ip4/127.0.0.1/tcp/{p2p}",
                        f"base_node.p2p.public_addresses=/ip4/127.0.0.1/tcp/{p2p}", "base_node.p2p.allow_test_addresses=true", "base_node.use_libtor=false",
                        f"base_node.http_wallet_query_service.port={http}", "base_node.http_wallet_query_service.listen_ip=127.0.0.1",
                        "auto_update.check_interval=0", "localnet.p2p.seeds.dns_seeds="]
            if seed:
                settings.append(f"localnet.p2p.seeds.peer_seeds={seed}")
            else:
                seed = f"{key.group(1)}::/ip4/127.0.0.1/tcp/{p2p}"
                settings.append(flag)
            argv = [node, "-b", str(base), "--network", "localnet", "--non-interactive-mode", "--grpc-enabled", "--grpc-address", f"/ip4/127.0.0.1/tcp/{grpc}"]
            for s in settings:
                argv += ["-p", s]
            proc = self.spawn(f"node-{name}", argv, env)
            self.nodes[name] = {"proc": proc, "grpc": grpc, "http": http}
        for name in self.nodes:
            self.wait(lambda n=name: (self.tip(n) or {}).get("has_tip"), 600, f"node {name} has a tip")
        return {name: str(n["grpc"]) for name, n in self.nodes.items()}

    def tip(self, name: str) -> dict | None:
        opener = urllib.request.build_opener(urllib.request.ProxyHandler({}))
        try:
            with opener.open(f"http://127.0.0.1:{self.nodes[name]['http']}/get_agc_tip", timeout=5) as r:
                return json.load(r)
        except (OSError, ValueError):
            return None

    def wait(self, done, timeout: float, what: str) -> None:
        end = time.monotonic() + timeout
        while not done():
            for name, n in self.nodes.items():
                if n["proc"].poll() is not None:
                    log = (self.work / "logs" / f"node-{name}.out").read_text(errors="replace")
                    raise Fail(f"node {name} ended (exit {n['proc'].returncode}) while waiting until {what}:\n{log[-2000:]}")
            if time.monotonic() > end:
                raise Fail(f"not within {timeout:.0f} s: {what}. Tips: " + ", ".join(f"{n}={self.tip(n)}" for n in self.nodes))
            time.sleep(1)

    def wait_same_tip(self, height: int) -> None:
        self.wait(lambda: j.at_tip(self.tip("b"), self.tip("a"), height), 600, f"both nodes are at one tip of height {height} or more")

    def stop(self) -> list[str]:
        """Ends every group started. Returns what is still there afterwards, by name."""
        for sig, patience in ((signal.SIGTERM, 30), (signal.SIGKILL, 10)):
            for _, proc in self.started:
                if group_alive(proc):
                    signal_group(proc, sig)
            end = time.monotonic() + patience
            while any(group_alive(p) for _, p in self.started) and time.monotonic() < end:
                time.sleep(0.2)
        left = [f"process group of {name} ({proc.pid})" for name, proc in self.started if group_alive(proc)]
        return left + [f"port {p} still listening" for p in self.ports if listening(p)]


# ---- the run --------------------------------------------------------------------------------------------------------------------
def redact(text: str) -> str:
    """For the result file: no seed words, no 1,200-character addresses, no home directory."""
    text = re.sub(r"^\s*\d{1,2}\. \S+$", "  [seed word]", text, flags=re.M)
    text = re.sub(r"\S{200,}", lambda m: f"{m.group(0)[:24]}…({len(m.group(0))} characters)", text)
    return text.replace(str(Path.home()), "~")


class Record:
    """The checks and the commands run. A check is "not run" until a verdict or a failure is written to it."""

    def __init__(self, checks: dict[str, str] = CHECKS):
        self.checks = {name: {"result": "not run", "what": what, "detail": ""} for name, what in checks.items()}
        self.commands: list[dict] = []
        self.now: str | None = None      # the check the run is working towards: an error there is that check's failure
        self.error: str | None = None

    def judge(self, name: str, verdict: Verdict) -> bool:
        ok, detail = verdict
        self.checks[name].update(result="passed" if ok else "failed", detail=redact(detail))
        say(f"{name}: {self.checks[name]['result'].upper()} ({self.checks[name]['detail'][:300]})")
        return ok

    def verdict(self) -> str:
        results = [c["result"] for c in self.checks.values()]
        if "failed" in results:
            return "FAIL"
        return "PASS" if all(r == "passed" for r in results) else "NOT RUN"


class Run:
    def __init__(self, world: World, page: str, record: Record):
        self.world, self.page, self.record = world, page, record
        self.tap_runs: list[tuple[list[str], dict]] = []
        self.ports: dict[str, str] = {}

    def command(self, who: str, argv: list[str], values: dict[str, str] | None = None, extra: list[str] | None = None) -> Done:
        """One command of the page, as `who` ("tap", "asker" or "miner") would type it."""
        argv = fill(argv, values or {})
        program = Path(argv[0]).name
        if program not in PROGRAMS:
            raise Fail(f"the page runs {argv[0]!r}: the run knows {', '.join(PROGRAMS)}")
        args = argv[1:] + (extra or [])
        stdin = ""
        if program != "agc_miner":
            args = ["--passphrase-stdin", *args]
            stdin = f"{PASSPHRASE}\n" + (f"{PASSPHRASE}\n{ACK}\n" if "create" in args else "")
        cwd = self.world.work / {"tap": "tap", "asker": "asker"}.get(who, "logs")
        env = self.world.env(who)
        if program == "agc-tap":
            self.tap_runs.append((args, dict(env)))
        start = time.monotonic()
        done = self.world.run([str(self.world.bins[program]), *args], cwd, env, stdin=stdin)
        self.record.commands.append({"who": who, "command": redact(shlex.join([program, *args])), "exit": done.rc, "seconds": round(time.monotonic() - start, 1),
                                     "stdout": redact(done.out)[-3000:], "stderr": redact(done.err)[-3000:]})
        return done

    def must(self, who: str, argv: list[str], values: dict[str, str] | None = None, extra: list[str] | None = None) -> str:
        done = self.command(who, argv, values, extra)
        if done.rc != 0:
            raise Fail(f"{who}: `{' '.join(argv[:6])}` exited {done.rc}: {(done.err or done.out).strip()[-800:]}")
        return done.out

    def holdings(self, who: str, commands: list[list[str]]) -> tuple[int, str]:
        """The page's `scan` and `list`, against this one's own node."""
        out = ""
        for argv in commands:
            if who == "tap":
                argv = [argv[0], "--wallet", TAP_WALLET, *argv[1:]]
            out = self.must(who, argv, {"PORT": self.ports["a" if who == "tap" else "b"]})
        return listing(out)

    def mine(self, argv: list[str], count: int, key: str) -> list[dict]:
        out = self.must("miner", argv, {"PORT": self.ports["a"], "KEY": key, "COUNT": str(count)}, extra=["--fail-fast"])
        blocks = [json.loads(line) for line in out.splitlines() if line.startswith("{")]
        if len(blocks) != count:
            raise Fail(f"the miner printed {len(blocks)} blocks of {count}")
        return blocks

    def tap_files(self) -> dict[str, bytes]:
        files = {}
        for root, prefix in ((self.world.work / "tap", ""), (self.world.work / "tap-home", "home/")):
            files.update({prefix + p.relative_to(root).as_posix(): p.read_bytes() for p in sorted(root.rglob("*")) if p.is_file()})
        return files

    def tap_state(self) -> tuple[list, list]:
        """The tap's record (who was served) and the payment files it has written."""
        path = self.world.work / "tap" / f"{TAP_WALLET}.tap"
        entries = json.loads(path.read_text()) if path.is_file() else []
        return entries, sorted(n for n in self.tap_files() if n.endswith(".agcpay"))

    def play(self) -> None:
        r, page = self.record, page_commands(self.page)
        flag, amount = mining_flag(self.page), default_amount(self.page)
        markers = foundation_markers()

        r.now = "funded_by_mining"      # the two wallets are made before any node runs
        key = None
        for argv in page["tap-wallet"]:
            out = self.must("tap", argv)
            if "miner-key" in argv:
                key = out.strip()
        if not key or not re.fullmatch(r"[0-9a-f]{64}", key):
            raise Fail(f"the page's `miner-key` command gave {key!r}, not 64 hex digits")
        address = None
        for argv in page["wallet"]:
            out = self.must("asker", argv)
            if "address" in argv:
                address = next(iter(out.split()), None)
        if not address:
            raise Fail("the page's wallet commands printed no address")

        r.now = "private_network"
        constants = self.world.constants()
        per_epoch, maturity = constants["BLOCKS_PER_EPOCH"], constants["AGC_COINBASE_MATURITY"]
        count = funding_blocks(per_epoch, maturity)
        self.ports = self.world.start_network(flag)

        r.now = "funded_by_mining"
        before = self.holdings("tap", page["check"])
        say(f"mining {count} blocks to the tap's key")
        blocks = self.mine(page["mine"][0], count, key)
        r.now = "private_network"
        self.world.wait_same_tip(count)
        r.judge("private_network", (True, f"both nodes at height {count}"))
        r.now = "funded_by_mining"
        if not r.judge("funded_by_mining", judge_funded(before, self.holdings("tap", page["check"]), blocks, count, maturity)):
            return

        pay = page["pay"][0]
        r.now = "paid_once"
        say("first request")
        first = self.command("tap", pay, {"PORT": self.ports["a"], "ADDRESS": address})
        if not r.judge("paid_once", judge_paid(first, self.tap_state()[0], amount)):
            return

        r.now = "exact_amount_received"
        [block] = self.mine(page["mine"][0], 1, key)
        self.world.wait_same_tip(block["height"])
        got = self.holdings("asker", page["check"])
        r.judge("exact_amount_received", judge_received(block, got, amount))

        r.now = "second_refused"
        record_before, outbox_before = self.tap_state()
        say("second request, inside the limit")
        second = self.command("tap", pay, {"PORT": self.ports["a"], "ADDRESS": address})
        r.judge("second_refused", judge_refused(second))

        r.now = "second_sent_nothing"
        record_after, outbox_after = self.tap_state()
        [block] = self.mine(page["mine"][0], 1, key)
        self.world.wait_same_tip(block["height"])
        r.judge("second_sent_nothing", judge_nothing_sent((record_before, record_after), (outbox_before, outbox_after), block, (got, self.holdings("asker", page["check"]))))

        r.now = "no_foundation_key"
        r.judge("no_foundation_key", judge_no_foundation_key(self.tap_runs, self.tap_files(), markers))


def carry_out(world: World, page: str, record: Record, play=None) -> None:
    """The run, and then the stop, whatever happened. An error is the failure of the check it kept from a verdict. `play` is another page's run
    (mine_block.py, pay.py): their `world` need only hold `started` and `stop`."""
    try:
        play() if play else Run(world, page, record).play()
    except KeyboardInterrupt as e:
        record.error = f"interrupted ({e or 'Ctrl-C'})"
        say(record.error)
    except Exception as e:     # noqa: BLE001 - every fault must reach the result file, after the stop
        record.error = redact(f"{type(e).__name__}: {e}")
        say(f"error: {record.error}")
        if record.now and record.checks[record.now]["result"] == "not run":
            record.judge(record.now, (False, record.error))
    finally:
        for sig in (signal.SIGINT, signal.SIGTERM, signal.SIGHUP):      # a second Ctrl-C must not leave processes behind
            signal.signal(sig, signal.SIG_IGN)
        if world.started:
            say("stopping everything this run started")
            left = world.stop()
            good = getattr(world, "stopped_words", None) or f"{len(world.started)} process groups gone, ports closed"
            record.judge("everything_stopped", (not left, f"still there: {left}" if left else good))


# ---- the command line -----------------------------------------------------------------------------------------------------------
def interrupt(signum: int, _frame) -> None:
    """A SIGTERM or a hangup ends the run as Ctrl-C does, so that what it started is stopped."""
    raise KeyboardInterrupt(signal.Signals(signum).name)


def git(*args: str) -> str:
    return subprocess.run(["git", "-C", str(REPO), *args], capture_output=True, text=True).stdout.strip()


def sha256_file(path: Path) -> str:
    h = hashlib.sha256()
    with path.open("rb") as f:
        for chunk in iter(lambda: f.read(1 << 20), b""):
            h.update(chunk)
    return h.hexdigest()


def write_result(out: Path, result: dict) -> None:
    out.parent.mkdir(parents=True, exist_ok=True)
    tmp = out.with_name(out.name + ".tmp")
    tmp.write_text(json.dumps(result, indent=1) + "\n")
    os.replace(tmp, out)


def main(argv: list[str]) -> int:
    ap = argparse.ArgumentParser(description=__doc__, formatter_class=argparse.RawDescriptionHelpFormatter)
    ap.add_argument("--node-bin", type=Path, default=REPO / "node" / "target" / "release", help="where agc_node and agc_miner are")
    ap.add_argument("--wallet-bin", type=Path, default=REPO / "wallet" / "target" / "release", help="where agc-wallet and agc-tap are")
    ap.add_argument("--prover-dir", type=Path, default=Path(os.environ.get("AGC_PLONK_DIR") or Path.home() / ".agc-plonk"))
    ap.add_argument("--work", type=Path, help="an empty or new directory for wallets, node data and logs (default: a new temporary one)")
    ap.add_argument("--out", type=Path, default=RESULT, help="the result file")
    ap.add_argument("--keep", action="store_true", help="keep the work directory after a PASS too")
    args = ap.parse_args(argv)

    bins = {name: (where / name).resolve() for where, names in ((args.node_bin, ("agc_node", "agc_miner")), (args.wallet_bin, ("agc-wallet", "agc-tap"))) for name in names}
    prover = args.prover_dir.resolve()
    needed = [*bins.values(), *(prover / n for n in ("agc_prover", "agc_payment.pk", "agc_payment.vk"))]
    record = Record()
    result = {"story": "28.4", "label": "[CANDIDATE]", "scope": "LocalNet, two nodes on 127.0.0.1, one operator. Nothing about a public network, a real network's delays or proof of work at a real difficulty.",
              "started": time.strftime("%Y-%m-%d %H:%M:%S %z"), "commit": git("rev-parse", "HEAD"), "tree_dirty": bool(git("status", "--porcelain", "--", "node", "wallet", "testnet/scripts", "docs/operations/test-coins.md"))}
    start = time.monotonic()
    missing = [str(p) for p in needed if not p.is_file()]
    if missing:
        record.error = redact(f"not run: these files are missing: {', '.join(missing)}")
        say(record.error)
    elif args.work and args.work.exists() and any(args.work.iterdir()):
        record.error = redact(f"not run: --work {args.work} is not empty")
        say(record.error)
    else:
        work = args.work.resolve() if args.work else Path(tempfile.mkdtemp(prefix="agc-coins-"))
        say(f"work directory: {work}")
        result["work"] = redact(str(work))
        result["binaries"] = {name: sha256_file(path) for name, path in bins.items()} | {"agc_prover": sha256_file(prover / "agc_prover")}
        for sig in (signal.SIGTERM, signal.SIGHUP):
            if signal.getsignal(sig) != signal.SIG_IGN:      # under nohup a hangup stays ignored
                signal.signal(sig, interrupt)
        carry_out(World(work, bins, prover), PAGE.read_text(), record)
    result.update(seconds=round(time.monotonic() - start), verdict=record.verdict(), error=record.error, checks=record.checks, commands=record.commands)
    write_result(args.out, result)
    if result["verdict"] == "PASS" and not args.keep:
        shutil.rmtree(work)
    say(f"{result['verdict']} after {result['seconds']} s; {args.out}")
    return {"PASS": 0, "FAIL": 1, "NOT RUN": 2}[result["verdict"]]


if __name__ == "__main__":
    sys.exit(main(sys.argv[1:]))
