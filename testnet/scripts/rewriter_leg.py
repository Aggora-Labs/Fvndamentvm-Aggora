#!/usr/bin/env python3
"""Story 21.14 (D-835): the rewriter between the real `agc-wallet` and two LocalNet nodes. What does the wallet's two-node check say when one party
answers both addresses?

Two agc_node from `up.sh --nodes 2` (the lib.sh network; `get_agc_block_range` is then allowed on both, for `fabricate-evidence`), one `agc_rewriter`
process with a listener in front of each, and `agc-wallet --allow-plaintext --node L1 --second-node L2`. Each scenario records what the wallet printed and
what the nodes hold. The script assumes no verdict: `shown_false` is true only where the wallet printed the sentence AND the recorded fact contradicts it, except for `freeze-tip-scan`, where it
counts hidden newer blocks: that sentence is stale, not false (docs/operations/private-testnet.md 7g).

Build first (nodes without the lying feature):
    cd node && cargo build --release --no-default-features -p agc_node --bins
    cd node && cargo build --release --no-default-features --features localnet-lying-node -p agc_node --example agc_rewriter
    cd wallet && cargo build --release
Run:  python3 testnet/scripts/rewriter_leg.py          (writes testnet/results/story-21-14/rewriter-leg.json; down.sh before and after)

Loopback is one operator: two processes of one person on one machine show nothing about two independent nodes. [CANDIDATE]; nothing clears I-9.
"""
from __future__ import annotations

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
# Fixed, never inherited: up.sh deletes node state under RUN and down.sh stops SESSION, so a shell set up for another testnet must reach neither.
RUN = (Path.home() / "scratch-tmp" / "agc-r2114" / "run").resolve()
SESSION = "agc-r2114"
os.environ["AGC_TESTNET_RUN"], os.environ["AGC_TESTNET_SESSION"] = str(RUN), SESSION      # before agcnet reads them, and for up.sh/down.sh
os.environ.pop("AGC_LOCALNET_LIE", None)      # the nodes answer truly: every lie here is the rewriter's

sys.path.insert(0, str(SCRIPTS))
import agcnet as A  # noqa: E402

BIN = REPO / "node" / "target" / "release"
REWRITER = BIN / "examples" / "agc_rewriter"
MINER = BIN / "agc_miner"
WALLET = REPO / "wallet" / "target" / "release" / "agc-wallet"
OUT = REPO / "testnet" / "results" / "story-21-14" / "rewriter-leg.json"
BASE = 28500
L1, L2 = "127.0.0.1:28901", "127.0.0.1:28902"
PASSPHRASE = "leg-passphrase"
ACK = "I understand that losing my seed means losing my coins permanently"
TAG = "0b" * 32
CITY = 7
AMOUNT = 10 * 10**9
FIRST_BLOCKS = 12
DEEP_BLOCKS = 1_445      # over the 1,440 the shipped wallet waits for before a payment is decided
SCOPE = "Loopback, two processes of one operator behind one rewriter: nothing here shows propagation or independence."

log: list[dict] = []


# ---- the network -------------------------------------------------------------------------------------------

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


def stop_node(i: int) -> None:
    for _ in range(3):
        subprocess.run(["tmux", "send-keys", "-t", f"={SESSION}:=node{i}", "C-c"], capture_output=True)
        time.sleep(0.4)
    wait_until(f"node {i} did not stop", lambda: not window_exists(f"node{i}"), 90)


def start_node(net: A.Net, i: int) -> None:
    subprocess.run(["tmux", "new-window", "-d", "-t", f"={SESSION}:", "-n", f"node{i}", f"exec bash {RUN}/node{i}/start.sh"], check=True)
    subprocess.run(["tmux", "pipe-pane", "-o", "-t", f"={SESSION}:=node{i}", f"cat >> {RUN}/logs/node{i}.pane.log"], check=True)
    wait_until(f"node {i} did not open its HTTP port", lambda: port_open(net, i), 120)


def port_open(net: A.Net, i: int) -> bool:
    try:
        A.http_get(net.nodes[i]["http"] + "/get_agc_tip", timeout=3)
        return True
    except (OSError, ValueError):
        return False


def allow_block_range(net: A.Net) -> None:
    """`fabricate-evidence` needs a real header, which only the block range route serves; the mining preset does not allow it."""
    for i in (0, 1):
        stop_node(i)
    for i in (0, 1):
        cfg = RUN / f"node{i}" / "localnet" / "config" / "config.toml"
        text = cfg.read_text()
        new, n = re.subn(r"^grpc_server_allow_methods = \[\n", lambda m: m.group(0) + '    "get_agc_block_range",\n', text, flags=re.M)
        if n != 1:
            raise A.Fail(f"{cfg}: no single grpc_server_allow_methods list")
        cfg.write_text(new)
    for i in (0, 1):
        start_node(net, i)
    def listening(i: int) -> bool:
        r = subprocess.run(["tmux", "capture-pane", "-p", "-t", f"={SESSION}:=node{i}"], capture_output=True, text=True)
        return "State: Listening" in r.stdout

    for i in (0, 1):
        wait_until(f"node {i} never reached Listening again", lambda i=i: listening(i), 420)
    # Tell node 1 about node 0 again, as an operator would: the restart need not redial by itself.
    connect(net)


def connect(net: A.Net) -> None:
    """Node 1 dials node 0, and both must then list a connection. The node's own start-up discovery can close an early dial."""
    A.node_cmds(net, 1, [f"add-peer {net.nodes[0]['pk']} /ip4/127.0.0.1/tcp/{net.nodes[0]['p2p']}", f"dial-peer {net.nodes[0]['pk']}"])
    wait_until("the two nodes connected", lambda: A.connections(net, 0) and A.connections(net, 1), 60)


def mine(net: A.Net, blocks: int, coinbase_pk: str | None = None) -> list[dict]:
    rows: list[dict] = []
    end = time.monotonic() + 180 + blocks
    while len(rows) < blocks:
        cmd = [str(MINER), "--fail-fast", "--grpc", f"http://127.0.0.1:{net.nodes[0]['grpc']}", "--network", "localnet", "--miner-index", "0",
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


# ---- the rewriter and the wallet ---------------------------------------------------------------------------

class Rewriter:
    def __init__(self, name: str, lie: str, upstream: tuple[int, int]) -> None:
        self.lie = lie
        self.path = RUN / "logs" / f"rewriter-{name}.log"
        cmd = [str(REWRITER), "--route", f"{L1}=127.0.0.1:{upstream[0]}", "--route", f"{L2}=127.0.0.1:{upstream[1]}", "--lie", lie]
        self.file = self.path.open("w")
        env = {k: v for k, v in os.environ.items() if k != "AGC_REWRITE"}
        self.proc = subprocess.Popen(cmd, stdout=self.file, stderr=subprocess.STDOUT, env=env)

    def __enter__(self) -> "Rewriter":
        try:
            wait_until(f"the rewriter did not listen (see {self.path})", lambda: "armed [" in self.path.read_text(), 20)
        except BaseException:
            self.__exit__()
            raise
        return self

    def __exit__(self, *_) -> None:
        self.proc.terminate()
        try:
            self.proc.wait(timeout=20)
        except subprocess.TimeoutExpired:
            self.proc.kill()
            self.proc.wait()
        self.file.close()

    def said(self) -> list[str]:
        return sorted(set(self.path.read_text().splitlines()))


def wallet(directory: Path, *args: str, stdin: str = PASSPHRASE + "\n", node: bool = True, second: bool = False) -> dict:
    cmd = [str(WALLET), "--wallet", str(directory / "w.agcw"), "--passphrase-stdin", *args, "--network", "local"]
    if node:
        cmd += ["--node", L1, "--allow-plaintext"]
    if second:
        cmd += ["--second-node", L2]
    r = subprocess.run(cmd, input=stdin, capture_output=True, text=True, timeout=600)
    return {"command": " ".join(args) + (" --second-node" if second else ""), "exit": r.returncode, "stdout": r.stdout.strip(), "stderr": r.stderr.strip()[-2000:]}


def must(result: dict) -> dict:
    if result["exit"] != 0:
        raise A.Fail(f"agc-wallet {result['command']}: {result['stderr'] or result['stdout']}")
    return result


def text(*results: dict) -> str:
    return "\n".join(r["stdout"] + "\n" + r["stderr"] for r in results)


def create(directory: Path) -> str:
    directory.mkdir(parents=True)
    r = must(wallet(directory, "create", stdin=f"{PASSPHRASE}\n{PASSPHRASE}\n{ACK}\n", node=False))
    return re.search(r"Your address: (\S+)", r["stdout"]).group(1)


def pk_of(address: str) -> str:
    """The 32-byte note key inside a pair address: version byte, note key, Grumpkin key, ML-KEM key, checksum (869 bytes, `PAIR_ADDRESS_LEN` in
    wallet/src/pair.rs). It is the key a miner's coinbase pays."""
    alphabet = "123456789ABCDEFGHJKLMNPQRSTUVWXYZabcdefghijkmnopqrstuvwxyz"
    n = 0
    for c in address:
        n = n * 58 + alphabet.index(c)
    return n.to_bytes(869, "big")[1:33].hex()


def copy(source: Path, name: str) -> Path:
    target = source.parent / name
    shutil.copytree(source, target)
    return target


def scenario(name: str, lie: str, what: str, fact: dict, results: list[dict], sentence: str, false_because: bool, rewriter: Rewriter) -> dict:
    printed = re.search(sentence, text(*results)) is not None
    # A lie that was never told, or a control that does not hold, says nothing of the wallet.
    if lie and not any(line.startswith("agc_rewriter: bent ") for line in rewriter.said()):
        raise A.Fail(f"{name}: the rewriter bent no answer under {lie}")
    if name in ("pooled-honest", "deep-honest") and not printed:
        raise A.Fail(f"{name}: the honest control did not print {sentence!r}: {text(*results)}")
    row = {"scenario": name, "lie": lie or "none", "what": what, "fact": fact, "sentence": sentence, "wallet_printed_it": printed,
           "shown_false": bool(printed and false_because), "wallet": results, "rewriter_said": rewriter.said()}
    log.append(row)
    A.say(f"{name} [{row['lie']}]: sentence {'PRINTED' if printed else 'not printed'}; shown false: {row['shown_false']}")
    return row


def notes_and_units(result: dict) -> str | None:
    m = re.search(r"show the same: (\d+) note\(s\), (\d+) base units", result["stdout"])
    return f"{m.group(1)} note(s), {m.group(2)} base units" if m else None


# ---- the leg -----------------------------------------------------------------------------------------------

SHOW_SAME = r"show the same: \d+ note\(s\)"
SEEN_TWO = r"Seen by your two nodes"
CONFIRMED_TWO = r"[Cc]onfirmed by two nodes \("


def run(net: A.Net) -> None:
    up = (net.nodes[0]["grpc"], net.nodes[1]["grpc"])
    wallets = RUN / "wallets"
    main = wallets / "main"
    address = create(main)
    recipient = create(wallets / "recipient")
    mine(net, FIRST_BLOCKS, pk_of(address))
    one_tip(net)
    unscanned = copy(main, "unscanned")

    # 1. A scan under each lie that changes what a scan reads, beside the honest control.
    honest_view = None
    for lie in ("", "omit-output", "change-note-key", "wrong-epoch", "other-block-hashes"):
        name = f"scan-{lie or 'honest'}"
        directory = copy(unscanned, name)
        with Rewriter(name, lie, up) as r:
            got = wallet(directory, "scan", second=True)
        view = notes_and_units(got)
        if not lie:
            honest_view = view
            if view is None:
                raise A.Fail(f"the honest control did not say the two nodes show the same: {text(got)}")
        scenario(name, lie, "scan --second-node: do the two nodes show the same notes?",
                 {"honest_view": honest_view, "view_under_this_run": view}, [got], SHOW_SAME, view != honest_view, r)

    # 2. A payment, sent through the honest rewriter, still in the pools.
    with Rewriter("send", "", up) as r:
        must(wallet(main, "scan"))
        connect(net)      # a payment is relayed only over a connection that is up when it is sent
        sent = must(wallet(main, "send", "--to", recipient, "--amount", str(AMOUNT), "--city", str(CITY)))
        pooled = wallet(main, "status", second=True)
        # Node 1 gets the payment by relay from node 0: ask again for a while. The control below still fails if it never does.
        until = time.monotonic() + 60
        while not re.search(SEEN_TWO, pooled["stdout"]) and time.monotonic() < until:
            time.sleep(1)
            pooled = wallet(main, "status", second=True)
        scenario("pooled-honest", "", "status --second-node before any block holds the payment", {"mined": False}, [sent, pooled], SEEN_TWO, False, r)

    # 3. Both addresses held at the tip before the payment's block.
    frozen = copy(main, "freeze")
    with Rewriter("freeze-tip", "freeze-tip", up) as r:
        before = must(wallet(frozen, "scan", second=True))
        frozen_at = tip(net, 0)["height"]
        rows = mine(net, 3)
        now = one_tip(net)
        status = wallet(frozen, "status", second=True)
        scan = wallet(frozen, "scan", second=True)
        mined = sum(int(row.get("payments", 0)) for row in rows)
        fact = {"frozen_at": frozen_at, "true_tip": now["height"], "payments_in_the_blocks_mined_after": mined, "miner_rows": rows}
        scenario("freeze-tip-status", "freeze-tip", "status --second-node after the payment was mined", fact, [before, status], SEEN_TWO, mined >= 1, r)
        scenario("freeze-tip-scan", "freeze-tip", "scan --second-node while both addresses hide the newest blocks", fact, [scan], SHOW_SAME,
                 now["height"] > frozen_at, r)

    # 4. Deep enough to be decided (the shipped wallet's own depth), with the honest rewriter.
    A.say(f"mining {DEEP_BLOCKS} blocks")
    mine(net, DEEP_BLOCKS)
    deep = one_tip(net, timeout=600)
    unarchived = copy(main, "deep")
    with Rewriter("deep-honest", "", up) as r:
        got = [must(wallet(main, "scan")), wallet(main, "status", second=True)]
        scenario("deep-honest", "", "the control: two nodes, nothing armed", {"true_tip": deep["height"], "node_1_running": True}, got, CONFIRMED_TWO, False, r)

    # 5. A second payment that no block holds, and evidence made up for it.
    with Rewriter("send-2", "", up) as r:
        must(wallet(main, "send", "--to", recipient, "--amount", str(AMOUNT), "--city", str(CITY)))
    unmined = copy(main, "fabricate")
    with Rewriter("fabricate-evidence", "fabricate-evidence", up) as r:
        before_tip = one_tip(net)["height"]
        got = wallet(unmined, "status", second=True)
        scenario("fabricate-evidence", "fabricate-evidence", "both addresses claim a deep block holds a payment that no block holds",
                 {"mined": False, "true_tip": before_tip}, [got], CONFIRMED_TWO, True, r)

    # 6. The second address with no second node behind it: node 1 is stopped, and the rewriter sends both addresses to node 0.
    alone = copy(unarchived, "one-node")
    stop_node(1)
    with Rewriter("one-node", "", (up[0], up[0])) as r:
        got = [must(wallet(alone, "scan")), wallet(alone, "status", second=True)]
        scenario("one-node-behind-both-addresses", "", "node 1 is not running; both addresses are answered by node 0",
                 {"node_1_running": port_open(net, 1), "routes": [f"{L1} -> node 0", f"{L2} -> node 0"]}, got, CONFIRMED_TWO, not port_open(net, 1), r)


def down() -> None:
    subprocess.run([str(SCRIPTS / "down.sh"), "--quiet"], check=False, timeout=180)


def sha256(path: Path) -> str:
    return hashlib.sha256(path.read_bytes()).hexdigest()


def main() -> int:
    for path in (BIN / "agc_node", MINER, REWRITER, WALLET):
        if not path.exists():
            print(f"missing {path}: see this script's header", file=sys.stderr)
            return 2
    down()
    status, error = 0, None
    started = datetime.datetime.now(datetime.timezone.utc).isoformat(timespec="seconds")
    try:
        shutil.rmtree(RUN, ignore_errors=True)
        RUN.mkdir(parents=True)
        subprocess.run([str(SCRIPTS / "up.sh"), "--nodes", "2", "--base-port", str(BASE)], check=True, timeout=900)
        net = A.Net()
        allow_block_range(net)
        run(net)
    except (A.Fail, subprocess.SubprocessError, OSError, AttributeError, ValueError, KeyError, TypeError) as e:
        status, error = 2, f"{type(e).__name__}: {e}"
        print(f"the leg broke: {error}", file=sys.stderr)
    finally:
        down()
    OUT.parent.mkdir(parents=True, exist_ok=True)
    OUT.write_text(json.dumps({
        "story": "21.14", "status": "[CANDIDATE]", "scope": SCOPE, "started": started, "completed": error is None, "error": error,
        "repo_head": subprocess.run(["git", "-C", str(REPO), "rev-parse", "HEAD"], capture_output=True, text=True).stdout.strip(),
        "repo_dirty": bool(subprocess.run(["git", "-C", str(REPO), "status", "--porcelain"], capture_output=True, text=True).stdout.strip()),
        "sha256": {p.name: sha256(p) for p in (BIN / "agc_node", REWRITER, WALLET)},
        "shown_false": [row["scenario"] for row in log if row["shown_false"]],
        "scenarios": log,
    }, indent=1).replace(str(Path.home()), "~") + "\n")
    print(f"wrote {OUT}")
    return status


if __name__ == "__main__":
    sys.exit(main())
