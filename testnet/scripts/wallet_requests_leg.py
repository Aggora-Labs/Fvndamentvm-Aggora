#!/usr/bin/env python3
"""Story 22.21 (D-836, AGC-17 report M-3 and R-2): the live leg. What do two different wallets ASK a node, command by command, byte for byte and in time?

Two `agc_node` of `up.sh --nodes 2` on loopback, BOTH built with `--features localnet-lying-node` (Story 21.13: with `AGC_LOCALNET_LIE` unset such a node answers truly and
records every wallet request in `lying_node_requests.jsonl` in its data directory; docs/operations/private-testnet.md 7f). The real `agc-wallet` is driven through every command for three
wallets (A, B, C) and a control (A' = A again from the same copy), five runs each of A, B and A', one of C, each run from a COPY of the wallet file; every run's lines are read by
`seq` from the node's record and compared by `wallet_requests_compare.py` (the pass lines P1 to P4 and the timing figures are defined there). Then the same under each of the
seven lies of 7f, armed on the first node alone. The node keeps no sender, so ONE wallet talks to a node at a time.

Build first (a SEPARATE target directory so the loops' builds and the release binaries CI greps are untouched; on server `source ~/toolchains/autotools/env.sh`, CARGO_BUILD_JOBS=4, no
LIBRARY_PATH):
    cd node && CARGO_TARGET_DIR=$HOME/scratch-tmp/agc-t2221 cargo build --release --locked --no-default-features --features localnet-lying-node -p agc_node --bins
    cd wallet && cargo build --release
Run:
    export AGC_PLONK_DIR=$HOME/.agc-plonk
    AGC_NODE_BIN_DIR=$HOME/scratch-tmp/agc-t2221/release python3 testnet/scripts/wallet_requests_leg.py        (down.sh before and after; writes testnet/results/story-22-21/)

NOT RUN when it was written: The founder's no-test window of 2026-12-09 to 2026-12-10 forbids it (an internal planning record (not published)). Written by reading; the first run may find
this script wrong in a place only a run shows (a wait, a path, a wallet flag): fix the script, never weaken a pass line.

Loopback, one operator, one wallet at a time: this says what a node CAN read in the measured cases, never that a wallet hides anything. `[CANDIDATE]`; nothing clears I-9.
"""
from __future__ import annotations

import argparse
import datetime
import hashlib
import json
import os
import re
import shutil
import subprocess
import sys
import time
from pathlib import Path

REPO = Path(__file__).resolve().parents[2]
SCRIPTS = REPO / "testnet" / "scripts"
# Fixed, never inherited: up.sh deletes node state under RUN and down.sh stops SESSION, so a shell set up for another testnet must reach neither. NOT the names of
# rewriter_leg.py (agc-r2114) or of any other leg.
RUN = (Path.home() / "scratch-tmp" / "agc-r2221" / "run").resolve()
SESSION = "agc-r2221"
os.environ["AGC_TESTNET_RUN"], os.environ["AGC_TESTNET_SESSION"] = str(RUN), SESSION      # before agcnet reads them, and for up.sh/down.sh
os.environ.pop("AGC_LOCALNET_LIE", None)      # every node starts honest; a lie is armed by the leg, on one node, for one restart

sys.path.insert(0, str(SCRIPTS))
import agcnet as A  # noqa: E402
import wallet_requests_compare as W  # noqa: E402

BIN = Path(os.environ.get("AGC_NODE_BIN_DIR", "")) if os.environ.get("AGC_NODE_BIN_DIR") else None
WALLET = REPO / "wallet" / "target" / "release" / "agc-wallet"
OUT = REPO / "testnet" / "results" / "story-22-21"
BASE = 28700
PASSPHRASE = "leg-passphrase"
ACK = "I understand that losing my seed means losing my coins permanently"
TAG = "0b" * 32
AMOUNT = 10 * 10**9
LYING_MARKER = b"AGC-LOCALNET-LYING-NODE-MARKER-9f3c1a7e5b2d4806"
REQUEST_LOG = "lying_node_requests.jsonl"
LIES = ("omit-output", "change-note-key", "wrong-epoch", "fabricate-evidence", "refuse-and-relay", "freeze-tip", "other-block-hashes")
SEND_UNDER = ("refuse-and-relay", "fabricate-evidence", "freeze-tip")     # the other four leave a send's requests as in the honest run, by reading (7f)
LIE_COMMANDS = ("scan", "rescan --from H", "status", "city show --node")

# The chain (T4). The buckets of Story 22.9 are 16 blocks counted from block 1: window_start(h, 16) = 1 + ((h - 1) // 16) * 16.
K = 5
HEIGHT_A = 1 + 16 * K + 3                  # 84
HEIGHT_B = 1 + 16 * K + 11                 # 92: the same bucket (81..96) as A, another height
HEIGHT_C = 1 + 16 * (K - 3) + 5            # 38: three buckets below
CHAIN_TOP = 130                            # at least 120 blocks, and at least 20 after the payment's block (85)
CITY_OF = {"A": 7, "B": 3011}
CITY_OF["C"], CITY_OF["Aprime"] = CITY_OF["A"], CITY_OF["A"]          # C and A' are copies of A's file
CITY_SET = {"A": 9, "B": 12, "C": 9, "Aprime": 9}                      # `city set --node`: a city A and B each choose anew
RESCAN_FROM = {"A": 83, "B": 83, "Aprime": 83, "C": 35}               # inside each wallet's own bucket and at most its stored height + 1

log: list[str] = []


def say(msg: str) -> None:
    A.say(msg)
    log.append(msg)


def window_start(height: int, span: int = 16) -> int:
    return 1 + ((height - 1) // span) * span if height else 0


# ---- the network (as rewriter_leg.py does it; copied, not imported: that file fixes its own RUN and SESSION when it is imported) ------------------------------------

def tip(net: A.Net, i: int) -> dict | None:
    try:
        d = A.http_get(net.nodes[i]["http"] + "/get_agc_tip", timeout=3)
    except (OSError, ValueError):
        return None
    return d if d.get("has_tip") else None


def wait_until(what: str, ready, timeout: float):
    end = time.monotonic() + timeout
    while time.monotonic() < end:
        got = ready()
        if got:
            return got
        time.sleep(0.5)
    raise A.Fail(f"{what}: not within {timeout:.0f} s")


def one_tip(net: A.Net, timeout: float = 180) -> dict:
    def ready():
        a, b = tip(net, 0), tip(net, 1)
        return a if a and b and a["hash"] == b["hash"] else None
    return wait_until("the two nodes on one tip", ready, timeout)


def window_exists(name: str) -> bool:
    r = subprocess.run(["tmux", "list-windows", "-t", f"={SESSION}", "-F", "#{window_name}"], capture_output=True, text=True)
    return name in r.stdout.split()


def stop_node(net: A.Net, i: int) -> None:
    w = net.nodes[i]["window"]
    for _ in range(3):
        subprocess.run(["tmux", "send-keys", "-t", f"={SESSION}:={w}", "C-c"], capture_output=True)
        time.sleep(0.4)
    wait_until(f"node {i} did not stop", lambda: not window_exists(w), 90)


def listening(net: A.Net, i: int) -> bool:
    r = subprocess.run(["tmux", "capture-pane", "-p", "-t", f"={SESSION}:={net.nodes[i]['window']}"], capture_output=True, text=True)
    return "State: Listening" in r.stdout


def _http_alive(net: A.Net, i: int) -> bool:
    try:
        A.http_get(net.nodes[i]["http"] + "/get_agc_tip", timeout=3)
        return True
    except (OSError, ValueError):
        return False


def connect(net: A.Net) -> None:
    """Node 1 dials node 0, and both must then list a connection. The node's own start-up discovery can close an early dial."""
    A.node_cmds(net, 1, [f"add-peer {net.nodes[0]['pk']} /ip4/127.0.0.1/tcp/{net.nodes[0]['p2p']}", f"dial-peer {net.nodes[0]['pk']}"])
    wait_until("the two nodes connected", lambda: A.connections(net, 0) and A.connections(net, 1), 60)


def restart_node(net: A.Net, i: int, lie: str | None = None) -> None:
    """Stops node i (a graceful ^C, as rewriter_leg.py does), starts it again, arming `lie` for this start only (`AGC_LOCALNET_LIE`; an empty value is none), and waits until it
    listens and its record file is new. The restart empties the node's request record and its pool (both are in memory or emptied at start), which the leg relies on."""
    stop_node(net, i)
    A.start_node(net, i, env={"AGC_LOCALNET_LIE": lie or ""})
    wait_until(f"node {i} did not open its HTTP port", lambda: _http_alive(net, i), 180)
    wait_until(f"node {i} never reached Listening again", lambda: listening(net, i), 420)
    wait_until(f"node {i} has no record file", lambda: record_path(net, i) is not None, 30)
    if net.n > 1:
        connect(net)
        one_tip(net)


def mine(net: A.Net, blocks: int, coinbase_pk: str | None = None) -> list[dict]:
    rows: list[dict] = []
    end = time.monotonic() + 180 + blocks
    while len(rows) < blocks:
        cmd = [str(BIN / "agc_miner"), "--fail-fast", "--grpc", f"http://127.0.0.1:{net.nodes[0]['grpc']}", "--network", "localnet", "--miner-index", "0",
               "--blocks", str(blocks - len(rows)), "--pause-ms", "0"]
        if coinbase_pk:
            cmd += ["--coinbase-pk", coinbase_pk, "--coinbase-tag", TAG]
        r = subprocess.run(cmd, capture_output=True, text=True, timeout=120 + 2 * blocks)
        rows += [json.loads(line) for line in r.stdout.splitlines() if line.startswith("{")]
        if len(rows) < blocks:
            if time.monotonic() > end:
                raise A.Fail(f"agc_miner: {len(rows)} of {blocks} blocks; last error: {r.stderr[-400:]}")
            time.sleep(1)
    return rows


def mine_to(net: A.Net, height: int, coinbase_pk: str | None = None) -> list[dict]:
    now = (tip(net, 0) or {"height": 0})["height"]
    if now > height:
        raise A.Fail(f"the chain is already at {now}, above {height}")
    rows = mine(net, height - now, coinbase_pk) if height > now else []
    got = one_tip(net)
    if got["height"] != height:
        raise A.Fail(f"the chain is at {got['height']}, not the {height} asked for")
    return rows


# ---- the record -----------------------------------------------------------------------------------------------------------

def record_path(net: A.Net, i: int) -> Path | None:
    found = sorted(Path(net.nodes[i]["dir"]).rglob(REQUEST_LOG))
    return found[0] if found else None


def mark(net: A.Net, i: int) -> int:
    """How many lines the node has recorded so far: the `seq` the next request will carry."""
    path = record_path(net, i)
    if path is None:
        raise A.Fail(f"node {i} has no {REQUEST_LOG}: it is not a build with --features localnet-lying-node (AGC_NODE_BIN_DIR={BIN})")
    rec = W.read_record(path)
    if rec.truncated:
        raise A.Fail(f"node {i}'s record is full ({W.MAX_RECORDED_REQUESTS} lines): later requests are not recorded; restart the node")
    return rec.total


def lines_since(net: A.Net, i: int, since: int) -> list[dict]:
    path = record_path(net, i)
    if path is None:
        raise A.Fail(f"node {i} has no {REQUEST_LOG}: it is not a build with --features localnet-lying-node (AGC_NODE_BIN_DIR={BIN})")
    # The node writes a request's line when it answers, which can be just after the wallet has exited: wait until the file is whole and has stopped growing.
    settled, last, whole = 0, -1, False
    for _ in range(40):
        rec = W.read_record(path, since_seq=since)
        if not rec.partial_tail and rec.total == last:
            settled += 1
            if settled >= 3:
                whole = True
                break
        else:
            settled = 0
        last = rec.total
        time.sleep(0.25)
    if not whole:
        raise A.Fail(f"node {i}'s record did not settle in 10 s (still growing or a partial last line): the run's lines would be incomplete")
    rec = W.read_record(path, since_seq=since)
    if rec.truncated:
        raise A.Fail(f"node {i}'s record filled during a run: the comparison would be incomplete")
    return list(rec)


# ---- the wallet -------------------------------------------------------------------------------------------------------------

def addr(net: A.Net, i: int) -> str:
    return f"127.0.0.1:{net.nodes[i]['grpc']}"


def wallet(net: A.Net, directory: Path, *args: str, stdin: str = PASSPHRASE + "\n", node: bool = True, second: bool = False) -> dict:
    cmd = [str(WALLET), "--wallet", str(directory / "w.agcw"), "--passphrase-stdin", *args, "--network", "local"]
    if node:
        cmd += ["--node", addr(net, 0), "--allow-plaintext"]
    if second:
        cmd += ["--second-node", addr(net, 1)]
    t0 = time.monotonic()
    r = subprocess.run(cmd, input=stdin, capture_output=True, text=True, timeout=900)
    return {"command": " ".join(args) + (" --second-node" if second else ""), "exit": r.returncode, "stdout": r.stdout.strip(), "stderr": r.stderr.strip()[-2000:],
            "wall_s": round(time.monotonic() - t0, 2)}


def must(result: dict) -> dict:
    if result["exit"] != 0:
        raise A.Fail(f"agc-wallet {result['command']}: {result['stderr'] or result['stdout']}")
    return result


def create(net: A.Net, directory: Path) -> str:
    directory.mkdir(parents=True)
    r = must(wallet(net, directory, "create", stdin=f"{PASSPHRASE}\n{PASSPHRASE}\n{ACK}\n", node=False))
    return re.search(r"Your address: (\S+)", r["stdout"]).group(1)


def pk_of(address: str) -> str:
    """The 32-byte note key inside a pair address (version byte, then pk): the one the miner's coinbase pays (as agc_live.py's pair_address_pk)."""
    alphabet = "123456789ABCDEFGHJKLMNPQRSTUVWXYZabcdefghijkmnopqrstuvwxyz"
    n = 0
    for c in address:
        n = n * 58 + alphabet.index(c)
    raw = n.to_bytes((n.bit_length() + 7) // 8, "big")
    return raw[1:33].hex()


_copies = 0


def copy(source: Path, name: str) -> Path:
    """A COPY of a wallet directory (the wallet file, its outbox and archive), so every run of a command starts from the same stored state."""
    global _copies
    _copies += 1
    target = source.parent / f"{name}-{_copies}"
    shutil.copytree(source, target)
    return target


# ---- the commands ---------------------------------------------------------------------------------------------------------

COMMANDS = ("scan", "scan --second-node", "rescan", "rescan --from H", "status", "status --second-node", "city show --node", "city set --node", "send", "sweep")


def argv_of(cmd: str, label: str, payee: str) -> tuple[list[str], bool]:
    """The wallet's arguments for `cmd` as run by wallet `label`, and whether `--second-node` is added. `--node`, `--allow-plaintext` and `--network local` are added by `wallet`."""
    return {
        "scan": (["scan"], False),
        "scan --second-node": (["scan"], True),
        "rescan": (["rescan"], False),
        "rescan --from H": (["rescan", "--from", str(RESCAN_FROM[label])], False),
        "status": (["status"], False),
        "status --second-node": (["status"], True),
        "city show --node": (["city", "show"], False),
        "city set --node": (["city", "set", str(CITY_SET[label])], False),
        "send": (["send", "--to", payee, "--amount", str(AMOUNT)], False),      # the wallet's own default city (A: 7, B: 3011) is published
        "sweep": (["sweep"], False),
    }[cmd]


def run_command(net: A.Net, label: str, cmd: str, source: Path, payee: str, keep: str | None = None) -> dict:
    """One run of `cmd` by wallet `label` from a fresh copy of `source`, with the node's lines since it began (read by `seq`). `keep` names the copy so it can be used again."""
    directory = copy(source, keep or f"{label}-{re.sub('[^a-z]+', '_', cmd)}")
    args, second = argv_of(cmd, label, payee)
    marks = (mark(net, 0), mark(net, 1))
    result = wallet(net, directory, *args, second=second)
    row = {"label": label, "cmd": cmd, "dir": str(directory), "exit": result["exit"], "stdout": result["stdout"][-1500:], "stderr": result["stderr"], "wall_s": result["wall_s"],
           "lines": lines_since(net, 0, marks[0]), "lines_second": lines_since(net, 1, marks[1]) if second else []}
    say(f"{label} {cmd}: exit {result['exit']}, {len(row['lines'])} request(s) on node 0" + (f", {len(row['lines_second'])} on node 1" if second else ""))
    return row


def slug(cmd: str) -> str:
    return re.sub(r"[^a-z0-9]+", "-", cmd.lower()).strip("-")


def save_records(runs: dict, where: Path) -> None:
    where.mkdir(parents=True, exist_ok=True)
    for r in runs["all"]:
        for suffix, key in (("", "lines"), ("-node1", "lines_second")):
            if r[key]:
                path = where / f"{r.get('leg', 'honest')}-{slug(r['cmd'])}-{r['label']}-{r['k']}{suffix}.jsonl"
                path.write_text("".join(json.dumps(x) + "\n" for x in r[key]))


# ---- the chain and the wallets (T4) ---------------------------------------------------------------------------------------

def build_chain(net: A.Net) -> dict:
    """A at 84, B at 92, C (a copy of A's file taken at 38), a payee D, on a chain of CHAIN_TOP blocks with public notes (every block's coinbase), three coinbase notes of A's, one of
    B's, and ONE payment A -> B mined at block 85 (B's scan opens it, A's does not). Each stored height is reached by scanning when the chain had exactly that height."""
    wallets = RUN / "wallets"
    pa, pb = wallets / "a", wallets / "b"
    a_addr, b_addr = create(net, pa), create(net, pb)
    d_addr = create(net, wallets / "d")
    must(wallet(net, pa, "city", "set", str(CITY_OF["A"]), node=False))
    must(wallet(net, pb, "city", "set", str(CITY_OF["B"]), node=False))
    mine(net, 3, pk_of(a_addr))            # blocks 1..3: three coinbase (public) notes of A's
    mine(net, 1, pk_of(b_addr))            # block 4: one of B's
    mine_to(net, HEIGHT_C)
    must(wallet(net, pa, "scan"))
    pc = copy(pa, "c")                     # C: A's keys, notes and city, stopped three buckets below
    mine_to(net, HEIGHT_A)
    must(wallet(net, pa, "scan"))
    sender = copy(pa, "a-sender")          # the payment A -> B is built from a COPY, so A's own file stays at HEIGHT_A
    sent = must(wallet(net, sender, "send", "--to", b_addr, "--amount", str(AMOUNT)))
    rows = mine(net, 1)
    if sum(int(r.get("payments", 0)) for r in rows) < 1:
        raise A.Fail(f"the payment A -> B was not mined in block {HEIGHT_A + 1}: {sent['stdout'][-300:]}")
    mine_to(net, HEIGHT_B)
    must(wallet(net, pb, "scan"))
    top = mine_to(net, CHAIN_TOP)
    del top
    stored = {}
    for label, p, want in (("A", pa, HEIGHT_A), ("B", pb, HEIGHT_B), ("C", pc, HEIGHT_C)):
        # `list` prints nothing of the height; the copy's scan below says it. The check here is the leg's own: the wallets were scanned when the chain stood at `want`.
        stored[label] = {"dir": str(p), "stored_height": want, "bucket_start": window_start(want + 1)}
    if not (stored["A"]["bucket_start"] == stored["B"]["bucket_start"] != stored["C"]["bucket_start"]):
        raise A.Fail(f"the buckets are wrong: {stored}")
    return {"A": pa, "B": pb, "C": pc, "payee": d_addr, "a_address": a_addr, "b_address": b_addr, "stored": stored}


def check_recording(net: A.Net, scratch: Path) -> None:
    """7f: a harness must check that the record file is new and GROWS, else stop naming the build. A throwaway copy of a wallet asks node 0 for a scan, and node 1 for a
    scan's second node; each node's record must hold more lines afterwards."""
    for i in (0, 1):
        before = mark(net, i)
        directory = copy(scratch, f"probe-{i}")
        probe = wallet(net, directory, "scan", second=(i == 1))
        if mark(net, i) <= before:
            raise A.Fail(f"node {i} recorded nothing for a wallet request (exit {probe['exit']}: {probe['stderr'][-200:]}): AGC_NODE_BIN_DIR={BIN} is not a build with --features localnet-lying-node")


# ---- the legs -------------------------------------------------------------------------------------------------------------

def honest_leg(net: A.Net, w: dict, repeats: int) -> dict:
    """T3: every command, for A, B and the control A' (`repeats` runs each) and C (one run), each from a copy. Reads first, then the sends (the node is restarted before each:
    a payment in its pool would turn the next run's SubmitAgcPayment into a status-only run), then the status commands (a payment of each wallet in the pool), then sweep."""
    runs: dict = {"all": []}
    per: dict[str, dict[str, list[dict]]] = {}

    def do(cmd: str, label: str, k: int, source: Path, restart: bool = False, keep: str | None = None) -> dict:
        if restart:
            restart_node(net, 0)
        r = run_command(net, label, cmd, source, w["payee"], keep=keep)
        r["k"], r["leg"] = k, "honest"
        runs["all"].append(r)
        per.setdefault(cmd, {}).setdefault(label, []).append(r)
        return r

    sources = {"A": w["A"], "Aprime": w["A"], "B": w["B"], "C": w["C"]}
    order = ("A", "B", "Aprime")
    for cmd in ("scan", "scan --second-node", "rescan", "rescan --from H", "city show --node", "city set --node"):
        for k in range(repeats):
            for label in order:
                do(cmd, label, k, sources[label])
        do(cmd, "C", 0, sources["C"])
    # send: a node with an empty pool before every run; the first run of A and B keeps its copy (the wallet's outbox now holds a payment) for `status`
    post_send: dict[str, Path] = {}
    for k in range(repeats):
        for label in order:
            r = do("send", label, k, sources[label], restart=True, keep=f"{label}-post-send" if k == 0 and label in ("A", "B") else None)
            if k == 0 and label in ("A", "B"):
                post_send[label] = Path(r["dir"])
    do("send", "C", 0, sources["C"], restart=True)
    # status: each wallet's payment is in the pool (offered by `submit` from the post-send copy; the offers are the leg's, not a measured run)
    status_src = {"A": post_send.get("A"), "Aprime": post_send.get("A"), "B": post_send.get("B"), "C": post_send.get("A")}
    if all(status_src.values()):
        for cmd in ("status", "status --second-node"):
            restart_node(net, 0)
            for label in ("A", "B"):
                outbox = sorted((post_send[label] / "outbox").glob("*.agcpay"))
                for f in outbox[:1]:
                    r = wallet(net, post_send[label], "submit", str(f))
                    say(f"offered {label}'s payment to the pool for `{cmd}`: exit {r['exit']}")
            for k in range(repeats):
                for label in order:
                    do(cmd, label, k, status_src[label])
            do(cmd, "C", 0, status_src["C"])
    else:
        say("no post-send copies of A and B: `status` runs on the wallets' stored state, with no payment in the outbox")
        for cmd in ("status", "status --second-node"):
            for k in range(repeats):
                for label in order:
                    do(cmd, label, k, sources[label])
            do(cmd, "C", 0, sources["C"])
    for k in range(repeats):
        for label in order:
            do("sweep", label, k, sources[label])
    do("sweep", "C", 0, sources["C"])
    runs["per"] = per
    return runs


def analyses(per: dict) -> dict:
    out: dict = {}
    for cmd, by_label in per.items():
        def grab(key: str) -> dict:
            return {"A": [r[key] for r in by_label.get("A", [])], "B": [r[key] for r in by_label.get("B", [])],
                    "Aprime": [r[key] for r in by_label.get("Aprime", [])], "C": [r[key] for r in by_label.get("C", [])]}
        out[cmd] = W.analyze(grab("lines"))
        if any(r["lines_second"] for rs in by_label.values() for r in rs):
            out[f"{cmd} (second node's record)"] = W.analyze(grab("lines_second"))
        out[cmd]["exits"] = {label: [r["exit"] for r in rs] for label, rs in by_label.items()}
    return out


def lie_leg(net: A.Net, w: dict, lie: str, status_src: dict[str, Path | None]) -> dict:
    """T4: one lie armed on node 0. The honest control for the lie is A's requests at THIS tip (the node restarted unarmed), then the node is restarted armed and A and B run the
    read-only commands (and send under three of the lies). P4: A and B equal within the leg. What the lie changed in A's own requests against the honest run is a fact, not a pass line."""
    mine(net, 1)           # the chain moves one block between legs (the leg's sends enter the pool); both legs of one lie are at one tip
    one_tip(net)
    commands = LIE_COMMANDS + (("send",) if lie in SEND_UNDER else ())
    sources = {"A": w["A"], "B": w["B"]}
    result: dict = {"lie": lie, "commands": {}}
    honest: dict[str, dict] = {}
    restart_node(net, 0)
    for cmd in commands:
        src = (status_src.get("A") if cmd == "status" else sources["A"]) or sources["A"]
        r = run_command(net, "A", cmd, src, w["payee"])
        r["k"], r["leg"] = 0, f"honest-before-{lie}"
        honest[cmd] = r
    restart_node(net, 0, lie)
    armed = {}
    for cmd in commands:
        row = {}
        for label in ("A", "B"):
            src = (status_src.get(label) if cmd == "status" else sources[label]) or sources[label]
            if cmd == "send":
                restart_node(net, 0, lie)       # an empty pool for each wallet's send
            r = run_command(net, label, cmd, src, w["payee"])
            r["k"], r["leg"] = 0, lie
            row[label] = r
        armed[cmd] = row
        p4 = W.compare(row["A"]["lines"], row["B"]["lines"])
        delta = W.compare(honest[cmd]["lines"], row["A"]["lines"])
        result["commands"][cmd] = {
            "p4_ok": p4["ok"], "p4_problems": p4["problems"],
            "a_against_honest_a_ok": delta["ok"], "a_against_honest_a_problems": delta["problems"],
            "requests": {"honest_a": len(honest[cmd]["lines"]), "lie_a": len(row["A"]["lines"]), "lie_b": len(row["B"]["lines"])},
            "exits": {"honest_a": honest[cmd]["exit"], "lie_a": row["A"]["exit"], "lie_b": row["B"]["exit"]},
        }
    result["runs"] = [honest[c] for c in commands] + [r for c in commands for r in armed[c].values()]
    return result


# ---- the record of the run ------------------------------------------------------------------------------------------------

LIMITS = """- One operator, one machine, loopback: no real latency, loss or routing, and a LocalNet's 60 s block is not waited. This measures what a node CAN read of a wallet's requests in these cases; it says nothing about two colluding nodes and it proves no wallet hides anything (Story 22.9's wording rule).
- The node's record keeps no sender: one wallet talked to a node at a time, in turn, and a run's lines are the lines since the command began (read by `seq`).
- Five repeats of each of A, B and the control A', one run of C. The timing figures are ranges over five runs on a busy machine: they are measured, never a pass line, and a control that separates voids the command's figure (Story 22.10 owns the response; DW-1358, L15).
- The compared field is the hash and size of the DECODED request, re-encoded: two requests with the same fields are equal; the content is not kept. Replies are not compared.
- The chain is 130 blocks of a LocalNet (epoch 10 blocks): public notes are present in every block (the coinbase leaf), the encrypted outputs are one payment's two. A real chain has far more of both.
- `status`, `city show` and `city set` make no scan, so C's runs of them say nothing of a bucket; C's `status` runs from A's post-send copy (the wallet with a payment in its outbox).
- Only wallets that stopped inside ONE 16-block bucket are expected to send the same bytes (Story 22.9); C, three buckets below, shows the stated residual.
- `sweep` needs an award note, and no wallet here holds one (an award needs a city key, a stage sync and a release, Story 9.x): the sweep ran as far as it goes without one (the term question and the scan, then it stops), and its status and submit legs are NOT measured here: that is a finding of this run, not a skip.
- `[CANDIDATE]`; nothing clears I-9."""


def figure(timing: dict | None) -> str:
    if not timing:
        return "n/a"
    if timing["void"]:
        return f"VOID (control separates at {timing['control_separates']})"
    ratio = timing["elapsed_ratio_a_to_b"]
    return f"{timing['separating_count']} of {timing['indices']} gap indices separate; elapsed A/B {ratio:.2f}" if ratio is not None else "n/a"


def render(meta: dict, an: dict, lies: list[dict], findings: list[str]) -> str:
    out = ["# Story 22.21: what the wallet's requests show a node, measured (D-836)", "",
           f"`[CANDIDATE]`; nothing clears I-9. Run {meta['started']} at {meta['repo_head'][:12]}{' (dirty tree)' if meta['repo_dirty'] else ''}; completed: {meta['completed']}"
           + (f"; stopped with: {meta['error']}" if meta["error"] else "") + ".", "",
           "## Class table (T1, written from reading each command's code path before the first run)", "", W.render_classes(), "",
           "## What each command was expected to ask, against what was seen", "", W.render_expected(), "",
           "## Honest legs: P1 (A against B, one bucket), P2 (the control A against A'), P3 (C, another bucket), timing", "",
           "| command | methods seen | P1 | P2 | P3 | noise-limited | timing (measured, not a pass line) |", "|---|---|---|---|---|---|---|"]
    for cmd, a in an.items():
        p3 = "n/a" if a["p3"] is None else ("pass" if a["p3"]["ok"] else "FAIL")
        out.append(f"| {cmd} | {', '.join(a['methods']) or 'none'} | {'pass' if a['p1']['ok'] else 'FAIL'} | {'pass' if a['p2']['ok'] else 'FAIL'} | {p3} | "
                   f"{'YES' if a['comparer_noise_limited'] else 'no'} | {figure(a.get('timing'))} |")
    out += ["", "## Hostile legs: P4 (A against B under each lie) and what the lie changed in A's own requests", "",
            "| lie | command | P4 | A against the honest A at the same tip | requests (honest A / lied A / lied B) |", "|---|---|---|---|---|"]
    for leg in lies:
        for cmd, c in leg["commands"].items():
            same = "no change" if c["a_against_honest_a_ok"] else "CHANGED: " + "; ".join(c["a_against_honest_a_problems"][:2])
            r = c["requests"]
            out.append(f"| {leg['lie']} | {cmd} | {'pass' if c['p4_ok'] else 'FAIL: ' + '; '.join(c['p4_problems'][:2])} | {same} | {r['honest_a']} / {r['lie_a']} / {r['lie_b']} |")
    out += ["", "`send` ran under `refuse-and-relay`, `fabricate-evidence` and `freeze-tip` only: the other four lies leave a send's requests as in the honest run, by reading (docs/operations/private-testnet.md 7f).", "",
            "## The view-tag ladder", "", "See `tag-ladder.txt` (`wallet/tests/story_22_21.rs`): the first-byte counts must fall by 2^8 a byte; the present tag is four bytes, a per-tag rate of 2^-32 = 2.3e-10, and a live scan of any feasible chain shows zero.", "",
            "## Findings", ""]
    out += [f"- {f}" for f in findings] or ["- none: every pass line held, nothing unlisted was asked."]
    out += ["", "## Limits, stated plainly", "", LIMITS, ""]
    return "\n".join(out)


def sha256(path: Path) -> str:
    return hashlib.sha256(path.read_bytes()).hexdigest()


def down() -> None:
    subprocess.run([str(SCRIPTS / "down.sh"), "--quiet"], check=False, timeout=180)


def findings_of(an: dict, lies: list[dict]) -> list[str]:
    out = []
    for cmd, a in an.items():
        bad = sorted({(label, e) for label, es in a.get("exits", {}).items() for e in es if e != 0})
        if bad and cmd != "sweep":
            out.append(f"`{cmd}` exited nonzero in some run ({bad}); the stderr is in requests-leg.json under `exits` and the comparison was still made")
        if not a["p1"]["ok"]:
            out.append(f"P1 FAILED for `{cmd}`: " + "; ".join(a["p1"]["problems"][:3]) + " (a difference in a SAME request is a finding: file it in the id block of the machine running, severity by what the request names, with the two hashes)")
        if not a["p2"]["ok"]:
            out.append(f"P2 (the control) FAILED for `{cmd}`: the comparer is noise-limited there: " + "; ".join(a["p2"]["problems"][:2]))
        if a["p3"] is not None and not a["p3"]["ok"]:
            out.append(f"P3 FAILED for `{cmd}`: " + "; ".join(a["p3"]["problems"][:2]))
        if a["unlisted"]:
            out.append(f"`{cmd}` asked unlisted method(s): {', '.join(a['unlisted'])}")
        if a.get("timing") and a["timing"]["void"]:
            out.append(f"timing of `{cmd}` is VOID: the control separates at gap indices {a['timing']['control_separates']}")
    for leg in lies:
        for cmd, c in leg["commands"].items():
            if not c["p4_ok"]:
                out.append(f"P4 FAILED under {leg['lie']} for `{cmd}`: " + "; ".join(c["p4_problems"][:2]))
    return out


def main() -> int:
    ap = argparse.ArgumentParser(description="Story 22.21: the live leg that records and compares every wallet command's requests (see the header)")
    ap.add_argument("--repeats", type=int, default=5, help="runs of each of A, B and the control A' (the spec says five)")
    ap.add_argument("--skip-hostile", action="store_true", help="run the honest legs only")
    ap.add_argument("--out", default=str(OUT))
    args = ap.parse_args()
    if args.repeats < 2:
        ap.error("--repeats must be at least 2 (a timing range over one run is a point)")
    out = Path(args.out)
    if BIN is None or not (BIN / "agc_node").exists() or not (BIN / "agc_miner").exists():
        print("AGC_NODE_BIN_DIR must name the directory of the localnet-lying-node build (see this script's header): agc_node and agc_miner are missing there", file=sys.stderr)
        return 2
    if not WALLET.exists():
        print(f"missing {WALLET}: cd wallet && cargo build --release", file=sys.stderr)
        return 2
    if LYING_MARKER not in (BIN / "agc_node").read_bytes():
        print(f"{BIN / 'agc_node'} was built WITHOUT --features localnet-lying-node: it would record nothing and the leg would compare nothing", file=sys.stderr)
        return 2
    down()
    status, error = 0, None
    started = datetime.datetime.now(datetime.timezone.utc).isoformat(timespec="seconds")
    runs: dict = {"all": []}
    an: dict = {}
    lies: list[dict] = []
    stored: dict = {}
    try:
        shutil.rmtree(RUN, ignore_errors=True)
        RUN.mkdir(parents=True)
        subprocess.run([str(SCRIPTS / "up.sh"), "--nodes", "2", "--base-port", str(BASE)], check=True, timeout=900)
        net = A.Net()
        wait_until("both nodes listening", lambda: listening(net, 0) and listening(net, 1), 420)
        connect(net)
        for i in (0, 1):
            wait_until(f"node {i} has no record file", lambda i=i: record_path(net, i) is not None, 60)
        w = build_chain(net)
        stored = w["stored"]
        check_recording(net, w["B"])
        runs = honest_leg(net, w, args.repeats)
        an = analyses(runs["per"])
        post = {label: next((Path(r["dir"]) for r in runs["all"] if r["cmd"] == "send" and r["label"] == label and r["k"] == 0), None) for label in ("A", "B")}
        if not args.skip_hostile:
            for lie in LIES:
                leg = lie_leg(net, w, lie, post)
                lies.append(leg)
                save_records({"all": leg["runs"]}, out / "records")
        save_records(runs, out / "records")
    except (A.Fail, subprocess.SubprocessError, OSError, AttributeError, ValueError, KeyError, TypeError, W.RecordError) as e:
        status, error = 2, f"{type(e).__name__}: {e}"
        print(f"the leg broke: {error}", file=sys.stderr)
    finally:
        down()
    meta = {
        "story": "22.21", "status": "[CANDIDATE]", "started": started, "completed": error is None, "error": error,
        "repo_head": subprocess.run(["git", "-C", str(REPO), "rev-parse", "HEAD"], capture_output=True, text=True).stdout.strip(),
        "repo_dirty": bool(subprocess.run(["git", "-C", str(REPO), "status", "--porcelain"], capture_output=True, text=True).stdout.strip()),
        "node_bin_dir": str(BIN), "sha256": {"agc_node": sha256(BIN / "agc_node"), "agc-wallet": sha256(WALLET)},
        "heights": {"A": HEIGHT_A, "B": HEIGHT_B, "C": HEIGHT_C, "chain_top": CHAIN_TOP}, "stored": stored, "repeats": args.repeats,
    }
    findings = findings_of(an, lies)
    if error and not an:
        findings = [f"THE LEG STOPPED BEFORE ANY COMPARISON WAS MADE ({error}); nothing below says a pass line held"]
    out.mkdir(parents=True, exist_ok=True)
    (out / "requests-leg.json").write_text(json.dumps({
        **meta, "class_table": {m: list(v) for m, v in W.REQUEST_CLASSES.items()}, "expected": W.EXPECTED_BY_COMMAND,
        "analysis": an, "hostile": [{k: v for k, v in leg.items() if k != "runs"} for leg in lies], "findings": findings, "log": log[-400:],
        "exits": {f"{r['label']}|{r['cmd']}|{r['k']}": {"exit": r["exit"], "stderr": r["stderr"][-300:]} for r in runs["all"] if r["exit"] != 0},
    }, indent=1).replace(str(Path.home()), "~") + "\n")
    (out / "RESULTS.md").write_text(render(meta, an, lies, findings).replace(str(Path.home()), "~"))
    print(f"wrote {out / 'requests-leg.json'} and {out / 'RESULTS.md'}")
    return status


if __name__ == "__main__":
    sys.exit(main())
