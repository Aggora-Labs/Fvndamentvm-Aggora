#!/usr/bin/env python3
"""Stop a real node that has no terminal with SIGTERM and SIGINT, and start it again. LocalNet test tooling, `[CANDIDATE]`.

One node, alone, on a data directory of its own. Each stop must end the process by itself with exit status 0 within BOUND_S, and
the next start must open the same data directory and serve its tip. SIGHUP, ignored by the parent as `nohup` does, must not stop it.

    cargo build --locked --release -p agc_node --bin agc_node        (in node/)
    python3 testnet/scripts/stop_in_order.py [--bin node/target/release/agc_node]

Prints one line per case and PASS or FAIL at the end. The data directory is removed after a PASS and kept after a FAIL.
"""
from __future__ import annotations

import argparse
import json
import shutil
import signal
import socket
import subprocess
import sys
import tempfile
import time
import urllib.request
from pathlib import Path

REPO = Path(__file__).resolve().parents[2]
STARTED = "Node started in non-interactive mode"
STOPPED = "Goodbye!"
START_S = 300   # a first start works out the genesis and may be slow on a busy machine
BOUND_S = 45    # below the node's own time limit of 60 s, after which it ends with a status that is not 0


class Fail(Exception):
    pass


def free_port() -> int:
    with socket.socket() as s:
        s.bind(("127.0.0.1", 0))
        return s.getsockname()[1]


def catches(pid: int, sig: int) -> bool:
    """Whether the process has a handler for `sig` (Linux)."""
    for line in Path(f"/proc/{pid}/status").read_text().splitlines():
        if line.startswith("SigCgt:"):
            return bool(int(line.split()[1], 16) >> (sig - 1) & 1)
    return False


class Node:
    def __init__(self, binary: Path, base: Path):
        self.binary, self.base = binary, base
        self.p2p, self.http = free_port(), free_port()
        self.starts = 0
        self.proc: subprocess.Popen | None = None
        self.out = base / "node-0.out"

    def args(self) -> list[str]:
        address = f"/ip4/127.0.0.1/tcp/{self.p2p}"
        settings = ["base_node.p2p.transport.type=tcp", f"base_node.p2p.transport.tcp.listener_address={address}",
                    f"base_node.p2p.public_addresses={address}", "base_node.p2p.allow_test_addresses=true", "base_node.use_libtor=false",
                    f"base_node.http_wallet_query_service.port={self.http}", "base_node.http_wallet_query_service.listen_ip=127.0.0.1",
                    "localnet.p2p.seeds.dns_seeds=", "auto_update.check_interval=0"]
        args = [str(self.binary), "--network", "localnet", "-b", str(self.base), "--non-interactive-mode", "--disable-splash-screen"]
        for setting in settings:
            args += ["-p", setting]
        return args

    def init(self) -> None:
        r = subprocess.run(self.args() + ["--init"], stdin=subprocess.DEVNULL, capture_output=True, text=True, timeout=START_S)
        if r.returncode != 0:
            raise Fail(f"--init ended with {r.returncode}: {(r.stderr or r.stdout)[-2000:]}")

    def start(self) -> None:
        """A new session, so there is no terminal, and SIGHUP ignored, as `nohup` leaves it."""
        self.starts += 1
        self.out = self.base / f"node-{self.starts}.out"
        with self.out.open("w") as out:
            self.proc = subprocess.Popen(self.args(), stdin=subprocess.DEVNULL, stdout=out, stderr=subprocess.STDOUT, start_new_session=True,
                                         preexec_fn=lambda: signal.signal(signal.SIGHUP, signal.SIG_IGN))

    def said(self) -> str:
        return self.out.read_text(errors="replace")

    def wait_until(self, what: str, ready, timeout: float = START_S) -> None:
        end = time.monotonic() + timeout
        while not ready():
            if self.proc.poll() is not None:
                raise Fail(f"the node ended with {self.proc.returncode} before {what}:\n{self.said()[-2000:]}")
            if time.monotonic() > end:
                raise Fail(f"no {what} within {timeout} s:\n{self.said()[-2000:]}")
            time.sleep(0.05)

    def tip(self) -> dict | None:
        try:
            with urllib.request.urlopen(f"http://127.0.0.1:{self.http}/get_agc_tip", timeout=5) as r:
                return json.load(r)
        except (OSError, ValueError):
            return None

    def wait_started(self) -> None:
        self.wait_until("the start", lambda: STARTED in self.said())
        self.wait_until("a tip", lambda: bool((self.tip() or {}).get("has_tip")))

    def stop(self, sig: signal.Signals) -> str:
        t0 = time.monotonic()
        self.proc.send_signal(sig)
        try:
            code = self.proc.wait(timeout=BOUND_S)
        except subprocess.TimeoutExpired:
            raise Fail(f"still running {BOUND_S} s after {sig.name}:\n{self.said()[-2000:]}") from None
        if code != 0 or STOPPED not in self.said():
            raise Fail(f"after {sig.name} the node ended with {code}, not an orderly 0:\n{self.said()[-2000:]}")
        return f"{sig.name}: exit 0 in {time.monotonic() - t0:.1f} s"

    def kill(self) -> None:
        if self.proc is not None and self.proc.poll() is None:
            self.proc.kill()
            self.proc.wait()


def run(node: Node) -> None:
    node.init()

    # During the start: as soon as the node catches SIGTERM, and before it says that it has started.
    node.start()
    node.wait_until("a SIGTERM handler", lambda: catches(node.proc.pid, signal.SIGTERM))
    if STARTED in node.said():
        raise Fail("the node had started before the signal could be sent: the start-up case was not tried")
    print("during the start,", node.stop(signal.SIGTERM), flush=True)

    for sig in (signal.SIGTERM, signal.SIGINT):
        node.start()
        node.wait_started()
        node.proc.send_signal(signal.SIGHUP)
        time.sleep(2)
        if node.proc.poll() is not None:
            raise Fail(f"SIGHUP, ignored by the parent, ended the node with {node.proc.returncode}")
        print("running,", node.stop(sig), flush=True)

    node.start()
    node.wait_started()
    print("started again on the same data directory:", node.tip(), flush=True)
    print(node.stop(signal.SIGTERM), flush=True)


def main() -> int:
    ap = argparse.ArgumentParser(description=__doc__.splitlines()[0])
    ap.add_argument("--bin", type=Path, default=REPO / "node" / "target" / "release" / "agc_node")
    args = ap.parse_args()
    if not args.bin.is_file():
        print(f"FAIL: no node program at {args.bin} (build it first, or pass --bin)")
        return 1
    base = Path(tempfile.mkdtemp(prefix="agc-stop-"))
    node = Node(args.bin.resolve(), base)
    try:
        run(node)
    except Fail as e:
        print(f"FAIL: {e}\nkept: {base}")
        return 1
    finally:
        node.kill()
    shutil.rmtree(base)
    print("PASS")
    return 0


if __name__ == "__main__":
    sys.exit(main())
