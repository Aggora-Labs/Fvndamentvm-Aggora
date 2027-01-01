#!/usr/bin/env python3
"""Upgrade a node, and go back: run the commands of docs/upgrade-and-go-back.md, as written, on two real builds, and then meet a build with other rules
(Story 28.8). LocalNet test tooling on 127.0.0.1, `[CANDIDATE]`.

    python3 testnet/scripts/upgrade_and_back.py --work DIR      the whole run (the first time builds the node three times over)

Three commits of this repository are built: OTHER (other rules: another genesis id), OLD (the owner's installed version) and NEW (the commit under
test, `HEAD`). The owner's node and wallet are installed from OLD. The page's marked blocks (`<!-- upgrade:NAME -->`) then upgrade them to NEW and go
back to OLD, on the same data directory and the same wallet file. A neighbour node stays on OLD throughout, as the rest of a network would.

It passes only if, after each change of program, the node shows the tip it had when it stopped while its neighbour is down (so the chain came from its
own disk), then follows and leads the neighbour; the wallet lists the same coins and sent payments, scans and pays; and a build of other rules is
refused by name, both ways, with nothing under the data directory or in the wallet file changed.

The wallet pays only with the pinned prover (`AGC_PLONK_DIR`, default `~/.agc-plonk`; circuits/plonk/cmd/agc_prover/install.sh). `--no-payment`
runs without it and says PARTIAL. What the test adds to the page, and only that: the loopback settings in the node's config.toml, `agc_miner`, and the
builds of OLD and OTHER. `--work` keeps the clones and the build folders for the next run; `--target` and `--other-target` put the build folders elsewhere.
Needs git, cargo and the node's build packages. It starts and stops its own processes only.
"""
from __future__ import annotations

import argparse
import hashlib
import json
import os
import queue
import re
import shutil
import signal
import socket
import subprocess
import sys
import threading
import time
import urllib.request
from pathlib import Path

REPO = Path(__file__).resolve().parents[2]
PAGE = REPO / "docs" / "upgrade-and-go-back.md"
INSTALL = REPO / "docs" / "install-and-join.md"
# The oldest commit of this history whose LocalNet genesis id is today's, and the one merged just before it, which has another.
OLD_COMMIT = "7b83312646360e98011fedc059e6af5238d9dac2"
OTHER_COMMIT = "fd22302be09df0a9a3d4413548f4e0eec13515e0"
STEPS = ("set", "keep", "keep-wallet", "build", "build-wallet", "compare", "stop", "swap", "start", "check", "back", "back-wallet")
SUBSTITUTED = ("NETWORK=testnet", "WALLET_NETWORK=test", "TARGET=origin/main")     # the lines of the `set` block a test changes
BLOCK = re.compile(r"^<!-- upgrade:([a-z-]+) -->\n```sh\n(.*?)^```$", re.M | re.S)
FENCE = re.compile(r"^```(\w*)$", re.M)

PASSPHRASE = "upgrade-and-back-passphrase"
ACK = "I understand that losing my seed means losing my coins permanently"
CITY = 1
FUND_BLOCKS = 12
AMOUNT = 10**9          # 1 AGC in base units, each payment
# What the wallet calls (the install's default list) and what the miner calls.
ALLOWED = ("get_version", "get_agc_template", "submit_agc_mined", "get_agc_tip", "submit_agc_payment", "get_agc_payment_status", "get_agc_city_counters",
           "get_agc_term", "get_agc_public_notes", "get_agc_encrypted_outputs", "get_agc_ciphertexts", "get_agc_header_range", "get_agc_founder_checkpoint")
PORT = {"owner": 29600, "neighbour": 29610, "other": 29620}        # p2p; gRPC is +1, HTTP +2 (the owner's HTTP port is the page's)


class Fail(Exception):
    pass


def say(msg: str) -> None:
    print(f"[{time.strftime('%H:%M:%S')}] {msg}", flush=True)


# ---- the page ------------------------------------------------------------------------------------------------------------------
def blocks(text: str) -> dict[str, str]:
    """The page's marked blocks by name. Refuses a shell block without a marker (it would never be run), a repeat and a wrong order."""
    found = [(m.group(1), m.group(2)) for m in BLOCK.finditer(text)]
    names = [n for n, _ in found]
    if names != list(STEPS):
        raise Fail(f"the page's marked blocks are {names}, the run expects {list(STEPS)}")
    opened = FENCE.findall(text)[0::2]     # every second fence line opens a block
    if len(opened) != len(found) or any(lang != "sh" for lang in opened):
        raise Fail(f"the page has {len(opened)} fenced blocks, {len(found)} of them marked: every block must be a marked ```sh block")
    return dict(found)


def substitute(block: str, network: str, wallet_network: str, target: str) -> str:
    """The page's `set` block with the test's values: exactly those three lines change."""
    lines = block.split("\n")
    for old, new in zip(SUBSTITUTED, (f"NETWORK={network}", f"WALLET_NETWORK={wallet_network}", f"TARGET={target}")):
        if lines.count(old) != 1:
            raise Fail(f"the page's set block does not hold the line {old!r} exactly once")
        lines[lines.index(old)] = new
    return "\n".join(lines)


def http_port(start_block: str) -> int:
    m = re.search(r"http_wallet_query_service\.port=(\d+)", start_block)
    if not m:
        raise Fail("the page's start block names no HTTP port")
    return int(m.group(1))


# ---- the verdicts (pure) -------------------------------------------------------------------------------------------------------
def judge_same_chain(before: dict, after: dict | None) -> list[str]:
    """Is `after` the tip `before`, healthy? `before` is what the node showed before it was stopped."""
    if not after or not after.get("has_tip"):
        return [f"no tip: {after}"]
    why = []
    if (after.get("height"), after.get("hash")) != (before.get("height"), before.get("hash")):
        why.append(f"the tip is height {after.get('height')} {str(after.get('hash'))[:16]}, it was height {before.get('height')} {str(before.get('hash'))[:16]}")
    if after.get("health") != "healthy":
        why.append(f"health is {after.get('health')!r}")
    return why


def changed_files(before: dict[str, str], after: dict[str, str]) -> list[str]:
    return sorted(n for n in set(before) | set(after) if before.get(n) != after.get(n))


def judge_version(output: str, commit: str) -> list[str]:
    """Is this the program of `commit`? `--version` names the commit it was built from."""
    return [] if commit in output else [f"the version line does not name commit {commit[:8]}: {output.strip()[-200:]}"]


def judge_node_refusal(code: int | None, output: str, data_genesis: str, program_genesis: str, changed: list[str]) -> list[str]:
    """A node of other rules on this data directory: it must end with an error, name the reason, both genesis ids and the one command, and change nothing."""
    why = []
    if code is None:
        why.append("it did not end: a program of other rules went on running on this data directory")
    elif code == 0:
        why.append("it ended with success")
    for words in ("starts from another genesis", "Nothing was changed or deleted", "mv -- ", data_genesis, program_genesis):
        if words not in output:
            why.append(f"the message does not hold {words!r}")
    if changed:
        why.append(f"files changed under the data directory: {changed[:5]}")
    return why


def judge_wallet_refusal(code: int, output: str, changed: list[str]) -> list[str]:
    why = []
    if code == 0:
        why.append("the command succeeded")
    for words in ("starts from another genesis", "Nothing was changed", "rescan"):
        if words not in output:
            why.append(f"the message does not hold {words!r}")
    if changed:
        why.append(f"wallet files changed: {changed[:5]}")
    return why


def require(why: list[str], what: str, output: str = "") -> None:
    if why:
        raise Fail(f"{what}: " + "; ".join(why) + (f"\n--- output ---\n{output[-3000:]}" if output else ""))


# ---- processes -----------------------------------------------------------------------------------------------------------------
def sh(args: list, cwd: Path | None = None, env: dict | None = None, data: str | None = None, timeout: float = 900, check: bool = True) -> subprocess.CompletedProcess:
    r = subprocess.run([str(a) for a in args], cwd=cwd, env=env, input=data, capture_output=True, text=True, timeout=timeout)
    if check and r.returncode != 0:
        raise Fail(f"{' '.join(str(a) for a in args)[:300]} failed ({r.returncode}):\n{(r.stderr or r.stdout).strip()[-3000:]}")
    return r


class Shell:
    """One terminal of the owner: the page's blocks run one after another in the same shell, so variables and the directory carry over."""

    def __init__(self, home: Path, env: dict, log: Path):
        self.home, self.log = home, log
        self.proc = subprocess.Popen(["bash", "--noprofile", "--norc"], cwd=home, env={**env, "HOME": str(home)},
                                     stdin=subprocess.PIPE, stdout=subprocess.PIPE, stderr=subprocess.STDOUT, start_new_session=True)
        self.lines: queue.Queue = queue.Queue()
        threading.Thread(target=self._read, daemon=True).start()

    def _read(self) -> None:
        for raw in self.proc.stdout:
            self.lines.put(raw.decode("utf-8", "replace"))
        self.lines.put(None)

    def run(self, name: str, script: str, timeout: float = 120) -> str:
        """Paste one block. Any command of it that fails ends the run."""
        say(f"page block `{name}`")
        file = self.home / f".block-{name}.sh"
        file.write_text(script)
        mark = f"@@end-{name}-{time.monotonic_ns()}"
        self.proc.stdin.write(f"set -e -o pipefail\n. '{file}' </dev/null\necho {mark}\n".encode())
        self.proc.stdin.flush()
        out, end = [], time.monotonic() + timeout
        with self.log.open("a") as log:
            log.write(f"\n===== block: {name} =====\n{script}----- output -----\n")
            while True:
                try:
                    line = self.lines.get(timeout=max(1.0, end - time.monotonic()))
                except queue.Empty:
                    raise Fail(f"block `{name}` did not finish within {timeout:.0f} s; the end of its output:\n{''.join(out[-30:])}") from None
                if line is None:
                    raise Fail(f"block `{name}` failed; the end of its output:\n{''.join(out[-40:])}")
                if line.strip().endswith(mark):
                    return "".join(out)
                out.append(line)
                log.write(line)
                log.flush()


def alive(pid: int) -> bool:
    try:
        os.kill(pid, 0)
    except ProcessLookupError:
        return False
    try:        # a finished process nothing has reaped yet is not running
        return Path(f"/proc/{pid}/stat").read_text().rsplit(")", 1)[1].split()[0] != "Z" or len(os.listdir(f"/proc/{pid}/task")) > 1
    except OSError:
        return False


def port_free(port: int) -> bool:
    with socket.socket() as s:
        s.setsockopt(socket.SOL_SOCKET, socket.SO_REUSEADDR, 1)
        try:
            s.bind(("127.0.0.1", port))
        except OSError:
            return False
    return True


def get(port: int, path: str) -> dict | None:
    try:
        with urllib.request.urlopen(f"http://127.0.0.1:{port}{path}", timeout=5) as r:
            return json.loads(r.read())
    except (OSError, ValueError):
        return None


def wait(what: str, ready, timeout: float = 300):
    """Poll `ready()` until it returns something true."""
    end = time.monotonic() + timeout
    while True:
        got = ready()
        if got:
            return got
        if time.monotonic() > end:
            raise Fail(f"{what}: not within {timeout:.0f} s")
        time.sleep(1)


def hashes(root: Path) -> dict[str, str]:
    """sha256 of every file under `root`, but for the lock files and the logs, which any program that looks at the directory writes."""
    out = {}
    for p in sorted(root.rglob("*")):
        if p.is_file() and not p.is_symlink() and p.name not in ("lock.mdb", "agc_node.lock") and p.suffix != ".log":
            out[str(p.relative_to(root))] = hashlib.sha256(p.read_bytes()).hexdigest()
    return out


def total(listing: str) -> int:
    """The `Total:` line of `agc-wallet list`, in base units."""
    m = re.search(r"^Total: (\d+)\.(\d{9}) AGC", listing, re.M)
    if not m:
        raise Fail(f"no `Total:` line in the listing:\n{listing[-1500:]}")
    return int(m.group(1)) * 10**9 + int(m.group(2))


def kept_after(amount: int, epochs: int) -> int:
    """What a coin of `amount` base units is worth after `epochs` whole epochs (docs/mechanisms.md section 4): what it owes to a city is rounded up.
    The factor is read from the frozen table."""
    table = (REPO / "reference" / "phase1-math" / "k_table.bin").read_bytes()
    k = int.from_bytes(table[16 * epochs:16 * epochs + 16], "little")
    return amount - -(-amount * (2**64 - k) // 2**64)


def judge_received(sent: str, listing: str, amount: int, per_epoch: int) -> list[str]:
    """Nothing when the payee holds each of the three payments at exactly what the rule leaves of it, else why not. The age of each is taken from the
    blocks the payer's wallet names, not from what the payee's wallet says. The payee's last scan ended at the last payment's block."""
    heights = [int(h) for h in re.findall(r"This wallet's scan: included, in block (\d+) of the chain", sent)]
    if sent.count("\npayment ") != 3 or len(heights) != 3:
        return [f"the payer's wallet does not show three payments in three blocks, but {heights}"]
    now = max(heights) // per_epoch
    want = sorted(kept_after(amount, now - h // per_epoch) for h in heights)
    held = sorted(int(a) * 10**9 + int(b) for a, b in re.findall(r"^(\d+)\.(\d{9}) AGC - held ", listing, re.M))
    if held != want or total(listing) != sum(want):
        return [f"the payee holds {held}, in all {total(listing)} base units, wanted {want} for payments in blocks {heights}"]
    return []


def address_pk(address: str) -> str:
    """The 32-byte note key inside a pair address (version byte, then pk): the one the miner's coinbase pays."""
    alphabet = "123456789ABCDEFGHJKLMNPQRSTUVWXYZabcdefghijkmnopqrstuvwxyz"
    n = 0
    for c in address:
        n = n * 58 + alphabet.index(c)
    return n.to_bytes((n.bit_length() + 7) // 8, "big")[1:33].hex()


# ---- a node, a wallet, a build ---------------------------------------------------------------------------------------------------
class Node:
    """A LocalNet node on loopback. The owner's is started and stopped by the page's blocks; the others by `start` and `stop` here."""

    def __init__(self, name: str, folder: Path, http: int):
        self.name, self.dir, self.http, self.p2p, self.grpc = name, folder, http, PORT[name], PORT[name] + 1
        self.proc: subprocess.Popen | None = None
        self.data, self.config, self.out = folder / "localnet" / "data", folder / "localnet" / "config", folder / "node.out"

    def configure(self, exe: Path) -> str:
        """`--init` as the install page does it, then the settings of a loopback network. Returns the node's public key."""
        sh([exe, "--network", "localnet", "--base-path", self.dir, "--init", "--non-interactive-mode"])
        cfg = self.config / "config.toml"
        text = cfg.read_text()
        allow = ", ".join(f'"{m}"' for m in ALLOWED)
        for table, lines in (("base_node", ["grpc_enabled = true", f'grpc_address = "/ip4/127.0.0.1/tcp/{self.grpc}"', "use_libtor = false",
                                            f"grpc_server_allow_methods = [{allow}]"]),
                             ("base_node.p2p", [f'public_addresses = ["/ip4/127.0.0.1/tcp/{self.p2p}"]', "allow_test_addresses = true"]),
                             ("base_node.p2p.transport", ['type = "tcp"', f'tcp.listener_address = "/ip4/127.0.0.1/tcp/{self.p2p}"']),
                             ("base_node.http_wallet_query_service", [f"port = {self.http}", 'listen_ip = "127.0.0.1"']),
                             ("auto_update", ["check_interval = 0"])):
            text = set_keys(text, table, lines)
        cfg.write_text(text)
        return re.search(r'"public_key":\s*"([0-9a-f]{64})"', (self.config / "base_node_id.json").read_text()).group(1)

    def seed(self, others: list[str]) -> None:
        (self.config / "seeds.toml").write_text("peer_seeds = [" + ", ".join(f'"{s}"' for s in others) + "]\n")

    def command(self, exe: Path) -> list:
        return [exe, "--network", "localnet", "--base-path", self.dir, "--non-interactive-mode"]

    def start(self, exe: Path) -> None:
        with self.out.open("ab") as out:
            self.proc = subprocess.Popen([str(a) for a in self.command(exe)], stdin=subprocess.DEVNULL, stdout=out, stderr=subprocess.STDOUT, start_new_session=True)

    def stop(self) -> None:
        if self.proc and self.proc.poll() is None:
            self.proc.terminate()
            try:
                self.proc.wait(timeout=60)
            except subprocess.TimeoutExpired:
                self.proc.kill()
                self.proc.wait()
                raise Fail(f"node {self.name} did not stop within 60 s of `kill`") from None
        self.proc = None

    def tip(self) -> dict | None:
        return get(self.http, "/get_agc_tip")

    def up(self) -> dict:
        """Wait until it answers with a tip."""
        def answer():
            if self.proc and self.proc.poll() is not None:
                raise Fail(f"node {self.name} ended with {self.proc.returncode}:\n{self.out.read_text()[-3000:]}")
            t = self.tip()
            return t if t and t.get("has_tip") else None
        return wait(f"node {self.name} did not answer", answer, 180)

    def hash_at(self, height: int) -> str:
        got = get(self.http, f"/get_agc_hash_at?height={height}")
        if not got:
            raise Fail(f"node {self.name} gives no hash at height {height}")
        return json.dumps(got, sort_keys=True)


def set_keys(text: str, table: str, lines: list[str]) -> str:
    """Put `lines` into the TOML table `[table]` (made if absent), taking out an uncommented line of the same key there."""
    keys = [line.split("=")[0].strip() for line in lines]
    out, here, placed = [], False, False
    skipping = False
    for line in text.split("\n"):
        head = re.match(r"\s*\[\s*([^\]]+?)\s*\]\s*(#.*)?$", line)
        if head:
            here, skipping = head.group(1) == table, False
            out.append(line)
            if here and not placed:
                out.extend(lines)
                placed = True
            continue
        if skipping:                       # the rest of a list that began on the replaced line
            skipping = "]" not in line.split("#")[0]
            continue
        if here and line.split("=")[0].strip() in keys and "=" in line:
            skipping = line.split("=", 1)[1].strip().startswith("[") and "]" not in line
            continue
        out.append(line)
    if not placed:
        out += ["", f"[{table}]", *lines]
    return "\n".join(out)


def mine(node: Node, miner: Path, n: int, pk: str) -> dict:
    """Mine `n` blocks on `node`, paying `pk`. Returns the node's tip after them."""
    before = node.tip()["height"]
    sh([miner, "--grpc", f"http://127.0.0.1:{node.grpc}", "--network", "localnet", "--fail-fast", "--blocks", n, "--coinbase-pk", pk, "--coinbase-tag", "44" * 32])
    return wait(f"node {node.name} did not reach height {before + n}", lambda: (t := node.tip()) and t["height"] >= before + n and t, 120)


def same_tip(a: Node, b: Node, what: str) -> dict:
    def equal():
        x, y = a.tip(), b.tip()
        return x if x and y and x.get("has_tip") and (x["height"], x["hash"]) == (y.get("height"), y.get("hash")) else None
    try:
        tip = wait(what, equal, 420)
    except Fail:
        raise Fail(f"{what}: {a.name} shows {a.tip()}, {b.name} shows {b.tip()}") from None
    say(f"{what}: both at height {tip['height']}, hash {tip['hash'][:16]}…")
    return tip


class Wallet:
    def __init__(self, folder: Path):
        self.dir, self.file = folder, folder / "my.agcw"
        folder.mkdir(parents=True, exist_ok=True)

    def run(self, exe: Path, *args: str, stdin: str = "", node: Node | None = None, check: bool = True) -> tuple[int, str]:
        cmd = [exe, "--wallet", self.file, "--passphrase-stdin", *args, "--network", "local"]
        if node:
            cmd += ["--node", f"127.0.0.1:{node.grpc}"]
        r = sh(cmd, data=f"{PASSPHRASE}\n{stdin}", check=check)
        return r.returncode, r.stdout + r.stderr

    def create(self, exe: Path) -> str:
        self.run(exe, "create", stdin=f"{PASSPHRASE}\n{ACK}\n")
        out = self.run(exe, "address")[1]
        found = max(re.findall(r"[1-9A-HJ-NP-Za-km-z]{40,}", out), key=len, default=None)
        if not found:
            raise Fail(f"no address in:\n{out}")
        return found


def build(src: Path, target: Path, bins: Path, env: dict, jobs: int, wallet: bool = True) -> None:
    """The programs of the checkout `src`, built with its lock files into `target`, copied to `bins`."""
    bins.mkdir(parents=True, exist_ok=True)
    steps = [("node", ["-p", "agc_node", "--bin", "agc_node", "--bin", "agc_miner"], ("agc_node", "agc_miner"))]
    if wallet:
        steps.append(("wallet", [], ("agc-wallet",)))
    for folder, what, names in steps:
        t = time.monotonic()
        sh(["cargo", "build", "--release", "--locked", "-j", jobs, *what], cwd=src / folder, env={**env, "CARGO_TARGET_DIR": str(target)}, timeout=3 * 3600)
        say(f"built {folder} of {src.name} in {time.monotonic() - t:.0f} s")
        for name in names:
            shutil.copy2(target / "release" / name, bins / name)


def clone(dest: Path, commit: str) -> None:
    if not (dest / ".git").exists():
        sh(["git", "clone", "--quiet", "--no-checkout", REPO, dest])
    sh(["git", "-C", dest, "fetch", "--quiet", "origin", "+refs/heads/*:refs/remotes/origin/*"])
    sh(["git", "-C", dest, "checkout", "--quiet", "--force", "--detach", commit])


def genesis_id(exe: Path) -> str:
    return sh([exe, "--network", "localnet", "--print-genesis-id"]).stdout.strip().split("\n")[-1]


def refused_start(node: Node, exe: Path, timeout: float = 240) -> tuple[int | None, str]:
    """Start a node that is expected to refuse. `None` for the code: it was still running after `timeout` and was killed."""
    try:
        r = subprocess.run([str(a) for a in node.command(exe)], stdin=subprocess.DEVNULL, capture_output=True, text=True, timeout=timeout)
        return r.returncode, r.stdout + r.stderr
    except subprocess.TimeoutExpired as e:
        return None, str(e.stdout or "")


# ---- the run ---------------------------------------------------------------------------------------------------------------------
def run(args: argparse.Namespace) -> int:
    page = blocks(Path(args.page).read_text())
    http = http_port(page["start"])
    work = Path(args.work).resolve()
    work.mkdir(parents=True, exist_ok=True)
    log = work / "run.log"
    log.write_text("")
    for port in [http] + [p + d for p in PORT.values() for d in (0, 1, 2)]:
        if not port_free(port):
            raise Fail(f"port {port} of 127.0.0.1 is in use")
    plonk = Path(os.environ.get("AGC_PLONK_DIR") or Path.home() / ".agc-plonk")
    pay = not args.no_payment
    if pay and not (plonk / "agc_prover").exists():
        raise Fail(f"{plonk}/agc_prover is missing: install it (circuits/plonk/cmd/agc_prover/install.sh) or run with --no-payment")

    real_home = Path.home()
    env = {k: v for k, v in os.environ.items() if k != "CARGO_TARGET_DIR"}
    env.setdefault("CARGO_HOME", str(real_home / ".cargo"))
    env.setdefault("RUSTUP_HOME", str(real_home / ".rustup"))
    env.setdefault("AGC_PLONK_DIR", str(plonk))
    env["PATH"] = f"{env['CARGO_HOME']}/bin:{env['PATH']}"

    new_commit = sh(["git", "-C", REPO, "rev-parse", args.new]).stdout.strip()
    old_commit = sh(["git", "-C", REPO, "rev-parse", args.old]).stdout.strip()
    other_commit = sh(["git", "-C", REPO, "rev-parse", args.other]).stdout.strip()
    if sh(["git", "-C", REPO, "status", "--porcelain", "--", "node", "wallet"]).stdout.strip():
        say("WARNING: node/ or wallet/ has uncommitted changes; they are NOT in the NEW build (the commit is)")

    # The owner's home, as the install page leaves it: a clone, and the node's program under agc/bin.
    home = work / "home"
    src = home / "Fvndamentvm-Aggora"
    node_dir, wallet_dir = home / "agc", home / "agc-wallet"
    for folder in (node_dir, wallet_dir, home / "agc-wallet.before", work / "neighbour", work / "other", work / "payee", work / "other-wallet"):
        shutil.rmtree(folder, ignore_errors=True)
    (home / ".cargo").mkdir(parents=True, exist_ok=True)
    (home / ".cargo" / "env").write_text("")
    (node_dir / "bin").mkdir(parents=True)
    target = Path(args.target).resolve() if args.target else work / "target"
    other_target = Path(args.other_target).resolve() if args.other_target else work / "target-other"
    bins = {name: work / "bins" / name for name in ("old", "new", "other")}

    say(f"OTHER {other_commit[:8]}, OLD {old_commit[:8]}, NEW {new_commit[:8]}; log: {log}")
    clone(work / "src-other", other_commit)
    build(work / "src-other", other_target, bins["other"], env, args.jobs)
    clone(src, old_commit)
    target.mkdir(parents=True, exist_ok=True)
    for folder in ("node", "wallet"):          # the page reads `node/target` and `wallet/target` of the clone
        link = src / folder / "target"
        if link.is_symlink():
            link.unlink()
        link.symlink_to(target)
    build(src, target, bins["old"], env, args.jobs)
    old_node, old_miner = bins["old"] / "agc_node", bins["old"] / "agc_miner"
    old_wallet = src / "wallet" / "target" / "release" / "agc-wallet"        # where the owner runs it from
    shutil.copy2(old_node, node_dir / "bin" / "agc_node")
    for name, commit in (("old", old_commit), ("other", other_commit)):
        require(judge_version(sh([bins[name] / "agc_node", "--version"]).stdout, commit), f"the {name.upper()} node")

    ids = {name: genesis_id(folder / "agc_node") for name, folder in (("old", bins["old"]), ("other", bins["other"]))}
    say(f"genesis id: OLD {ids['old'][:16]}…, OTHER {ids['other'][:16]}…")
    if ids["old"] == ids["other"]:
        raise Fail(f"OTHER {other_commit[:8]} has the genesis id of OLD: it is no build of other rules")

    record: dict = {"old": old_commit, "new": new_commit, "other": other_commit, "genesis_id": ids["old"], "other_genesis_id": ids["other"], "payments": pay}
    owner, neighbour, other = Node("owner", node_dir, http), Node("neighbour", work / "neighbour", PORT["neighbour"] + 2), Node("other", work / "other", PORT["other"] + 2)
    wallet, payee, other_wallet = Wallet(wallet_dir), Wallet(work / "payee"), Wallet(work / "other-wallet")
    shell = Shell(home, env, log)

    def owner_pid() -> int:
        return int((node_dir / "node.pid").read_text())

    def owner_start() -> dict:
        owner.out = node_dir / "node.out"
        shell.run("start", page["start"])

        def answer():
            if not alive(owner_pid()):
                raise Fail(f"the owner's node ended:\n{owner.out.read_text()[-3000:]}")
            t = owner.tip()
            return t if t and t.get("has_tip") else None
        return wait("the owner's node did not answer", answer, 180)

    def owner_stop() -> None:
        shell.run("stop", page["stop"])
        if alive(owner_pid()):
            raise Fail("the owner's node is still running after the page's stop commands")

    try:
        key_owner = owner.configure(old_node)
        key_neighbour = neighbour.configure(old_node)
        owner.seed([f"{key_neighbour}::/ip4/127.0.0.1/tcp/{neighbour.p2p}"])
        neighbour.seed([f"{key_owner}::/ip4/127.0.0.1/tcp/{owner.p2p}"])
        address = wallet.create(old_wallet)
        payee_address = payee.create(old_wallet)
        pk = address_pk(address)

        def scan_and_list(exe: Path, node: Node) -> str:
            wallet.run(exe, "scan", node=node)
            return wallet.run(exe, "list")[1]

        def payment(exe: Path, via: Node, miner: Path, what: str) -> None:
            if not pay:
                return
            out = wallet.run(exe, "send", "--details-stdin", node=via, stdin=f"to {payee_address}\namount {AMOUNT}\ncity {CITY}\n\n")[1]
            log.open("a").write(f"\n===== payment: {what} =====\n{out}")
            if "accepted" not in out:
                raise Fail(f"{what}: the payment was not accepted:\n{out}")
            mine(via, miner, 1, pk)
            found = payee.run(exe, "scan", "--counts", node=via)[1]
            log.open("a").write(f"\n----- the payee's scan -----\n{found}{payee.run(exe, 'list')[1]}")
            say(f"{what}: payment accepted and mined")

        # ---- the old version makes a chain and a wallet ----
        say("== OLD: a chain, a wallet with coins, a payment")
        shell.run("set", substitute(page["set"], "localnet", "local", new_commit))      # the variables every later block uses
        neighbour.start(old_node)
        owner_start()
        neighbour.up()
        mine(owner, old_miner, FUND_BLOCKS, pk)
        same_tip(owner, neighbour, "OLD, the two nodes")
        scan_and_list(old_wallet, owner)
        payment(old_wallet, owner, old_miner, "OLD wallet and node")
        first = same_tip(owner, neighbour, "OLD, after the payment")
        list_old = scan_and_list(old_wallet, owner)
        sent_old = wallet.run(old_wallet, "sent")[1]
        if total(list_old) <= 0 or (pay and sent_old.count("\npayment ") != 1):
            raise Fail(f"the OLD wallet shows no coins, or not the one payment:\n{list_old}\n{sent_old}")
        kept = {p: hashlib.sha256(p.read_bytes()).hexdigest() for p in (owner.config / "config.toml", owner.config / "seeds.toml")}

        def neighbour_goes_on(what: str) -> dict:
            """The owner's node is down; the neighbour adds blocks and then stops too."""
            neighbour.up()
            tip = mine(neighbour, old_miner, 3, "11" * 32)
            say(f"{what}: the neighbour is at height {tip['height']} while the owner is down")
            return tip

        def check_kept(had: dict, what: str) -> None:
            require(judge_same_chain(had, owner_start()), what)
            if owner.hash_at(first["height"]) != hash_first:
                raise Fail(f"{what}: another hash at height {first['height']}")
            public_key = re.search(r'"public_key":\s*"([0-9a-f]{64})"', (owner.config / "base_node_id.json").read_text()).group(1)
            if public_key != key_owner or any(hashlib.sha256(p.read_bytes()).hexdigest() != h for p, h in kept.items()):
                raise Fail(f"{what}: the node's identity, config.toml or seeds.toml changed")
            say(f"{what}: with no peer, the node shows the tip it stopped at, height {had['height']}, and the same identity and settings")

        hash_first = owner.hash_at(first["height"])

        # ---- upgrade ----
        say("== UPGRADE, by the page")
        shell.run("keep", page["keep"])
        shell.run("keep-wallet", page["keep-wallet"])
        shell.run("build", page["build"], timeout=3 * 3600)
        shell.run("build-wallet", page["build-wallet"], timeout=3600)
        compare = shell.run("compare", page["compare"])
        if compare.split().count(ids["old"]) != 2:
            raise Fail(f"the page's compare block does not show the genesis id {ids['old']} twice:\n{compare}")
        stopped_at = owner.tip()
        owner_stop()
        neighbour_goes_on("upgrade")
        neighbour_tip = neighbour.tip()
        neighbour.stop()
        shell.run("swap", page["swap"])
        build(src, target, bins["new"], env, args.jobs, wallet=False)       # the miner of NEW; the node is the page's build
        new_node, new_miner = node_dir / "bin" / "agc_node", bins["new"] / "agc_miner"
        new_wallet = old_wallet                                               # the page rebuilt it in place
        record["node_sha256"] = {"old": hashlib.sha256(old_node.read_bytes()).hexdigest(), "new": hashlib.sha256(new_node.read_bytes()).hexdigest()}
        if record["node_sha256"]["old"] == record["node_sha256"]["new"] and old_commit != new_commit:
            raise Fail("the NEW node is byte for byte the OLD one: nothing was upgraded")
        check_kept(stopped_at, "NEW on OLD's data")
        if wallet.run(new_wallet, "list")[1] != list_old or wallet.run(new_wallet, "sent")[1] != sent_old:
            raise Fail("the NEW wallet does not list what the OLD wallet listed")
        say("NEW wallet: the same coins and sent payments, from the same file")
        require(judge_version(shell.run("check", page["check"]), new_commit), "after the upgrade")
        neighbour.start(old_node)
        require(judge_same_chain(neighbour_tip, wait("the upgraded node did not catch up", lambda: (t := owner.tip()) and t.get("height") == neighbour_tip["height"] and t, 420)),
                "NEW follows OLD")
        scan_and_list(new_wallet, owner)
        payment(new_wallet, owner, new_miner, "NEW wallet and node")
        mine(owner, new_miner, 2, pk)
        second = same_tip(owner, neighbour, "NEW leads, OLD follows")
        list_new = scan_and_list(new_wallet, owner)
        sent_new = wallet.run(new_wallet, "sent")[1]
        if total(list_new) <= 0 or (pay and sent_new.count("\npayment ") != 2):
            raise Fail(f"the NEW wallet shows no coins, or not the two payments:\n{list_new}\n{sent_new}")
        hash_second = owner.hash_at(second["height"])

        # ---- go back ----
        say("== GO BACK, by the page")
        owner_stop()
        stopped_at = second
        neighbour_goes_on("go back")
        neighbour_tip = neighbour.tip()
        neighbour.stop()
        shell.run("back", page["back"])
        shell.run("back-wallet", page["back-wallet"])
        if hashlib.sha256(new_node.read_bytes()).hexdigest() != record["node_sha256"]["old"]:
            raise Fail("the page's go-back commands did not put the OLD node back")
        check_kept(stopped_at, "OLD on NEW's data")
        if owner.hash_at(second["height"]) != hash_second:
            raise Fail("another hash at the height NEW left")
        if wallet.run(old_wallet, "list")[1] != list_new or wallet.run(old_wallet, "sent")[1] != sent_new:
            raise Fail("the OLD wallet does not list what the NEW wallet listed")
        say("OLD wallet: the same coins and sent payments as NEW left them")
        require(judge_version(shell.run("check", page["check"]), old_commit), "after going back")
        neighbour.start(old_node)
        wait("the node did not catch up after going back", lambda: (t := owner.tip()) and t.get("height") == neighbour_tip["height"] and t, 420)
        scan_and_list(old_wallet, owner)
        payment(old_wallet, owner, old_miner, "OLD wallet and node, after going back")
        mine(owner, old_miner, 2, pk)
        last = same_tip(owner, neighbour, "after going back")
        scan_and_list(old_wallet, owner)
        if pay:
            wallet_sent, payee_list = wallet.run(old_wallet, "sent")[1], payee.run(old_wallet, "list")[1]
            constants = json.loads(sh([old_node, "--network", "localnet", "--print-constants"]).stdout.strip().splitlines()[-1])
            require(judge_received(wallet_sent, payee_list, AMOUNT, constants["BLOCKS_PER_EPOCH"]), "after three payments", wallet_sent + payee_list)
            record["payee_received_base_units"] = total(payee_list)
        neighbour.stop()

        # ---- other rules ----
        say("== OTHER RULES: on this data directory and this wallet file")
        owner_stop()
        data_before, wallet_before = hashes(owner.data), hashes(wallet.dir)
        code, out = refused_start(owner, bins["other"] / "agc_node")
        require(judge_node_refusal(code, out, ids["old"], ids["other"], changed_files(data_before, hashes(owner.data))), "OTHER on this data directory", out)
        record["node_refusal"] = out[out.find("This node did not start"):][:1500] if "This node did not start" in out else out[-1500:]
        say("the node of other rules refused:\n" + record["node_refusal"].strip())
        code, out = wallet.run(bins["other"] / "agc-wallet", "list", check=False)
        require(judge_wallet_refusal(code, out, changed_files(wallet_before, hashes(wallet.dir))), "OTHER wallet on this file", out)
        say("the wallet of other rules refused:\n" + out.strip())

        say("== OTHER RULES: the other direction, upgrading a chain of other rules")
        key_other = other.configure(bins["other"] / "agc_node")
        other.seed([])
        other_pk = address_pk(other_wallet.create(bins["other"] / "agc-wallet"))
        other.start(bins["other"] / "agc_node")
        other.up()
        mine(other, bins["other"] / "agc_miner", 6, other_pk)
        other_wallet.run(bins["other"] / "agc-wallet", "scan", node=other)
        other_tip = other.tip()
        other.stop()
        data_before, wallet_before = hashes(other.data), hashes(other_wallet.dir)
        code, out = refused_start(other, node_dir / "bin" / "agc_node")
        require(judge_node_refusal(code, out, ids["other"], ids["old"], changed_files(data_before, hashes(other.data))), "this program on a data directory of other rules", out)
        code, out = other_wallet.run(old_wallet, "list", check=False)
        require(judge_wallet_refusal(code, out, changed_files(wallet_before, hashes(other_wallet.dir))), "this wallet on a file of other rules", out)
        say("refused the other way too; the program of other rules still opens its own chain")
        other.start(bins["other"] / "agc_node")
        require(judge_same_chain(other_tip, other.up()), "OTHER on its own data after the refusals")

        say("== OTHER RULES: a peer on the network")
        owner.seed([f"{key_other}::/ip4/127.0.0.1/tcp/{other.p2p}"])
        other.stop()
        other.seed([f"{key_owner}::/ip4/127.0.0.1/tcp/{owner.p2p}"])
        owner_start()
        other.start(bins["other"] / "agc_node")
        notice = "A peer starts its chain from another genesis"
        wait("neither node said that a peer starts from another genesis", lambda: notice in (node_dir / "node.out").read_text(), 420)
        require(judge_same_chain(last, owner.tip()), "the owner's chain beside a peer of other rules")
        say("the owner's node says so on its console and keeps its own chain")
        other.stop()
        owner_stop()
        owner.seed([f"{key_neighbour}::/ip4/127.0.0.1/tcp/{neighbour.p2p}"])

        # ---- nothing above did any harm ----
        check_kept(last, "after all the refusals")
        owner_stop()

        record["height"] = last["height"]
        record["verdict"] = "PASS" if pay else "PARTIAL: no payment was sent (--no-payment)"
        (work / "result.json").write_text(json.dumps(record, indent=2))
        say(json.dumps({k: v for k, v in record.items() if k != "node_refusal"}))
        return 0
    finally:
        for node in (neighbour, other):
            if node.proc and node.proc.poll() is None:
                node.proc.kill()
        pid_file = node_dir / "node.pid"
        if pid_file.exists() and alive(int(pid_file.read_text())):
            os.kill(int(pid_file.read_text()), signal.SIGKILL)
        shell.proc.kill()
        say(f"log: {log}")


def main(argv: list[str]) -> int:
    ap = argparse.ArgumentParser(description=__doc__, formatter_class=argparse.RawDescriptionHelpFormatter)
    ap.add_argument("--work", required=True, help="a folder for the clones, builds, nodes, wallets and the log (kept)")
    ap.add_argument("--page", default=str(PAGE))
    ap.add_argument("--old", default=OLD_COMMIT, help="the installed version (default: %(default).8s)")
    ap.add_argument("--new", default="HEAD", help="the version upgraded to (default: %(default)s)")
    ap.add_argument("--other", default=OTHER_COMMIT, help="a version with other rules (default: %(default).8s)")
    ap.add_argument("--target", help="the build folder of OLD and NEW (default: WORK/target)")
    ap.add_argument("--other-target", help="the build folder of OTHER (default: WORK/target-other)")
    ap.add_argument("--jobs", type=int, default=2)
    ap.add_argument("--no-payment", action="store_true", help="send no payment (no prover needed); the verdict is then PARTIAL")
    try:
        return run(ap.parse_args(argv))
    except Fail as e:
        say(f"FAIL: {e}")
        return 1


if __name__ == "__main__":
    sys.exit(main(sys.argv[1:]))
