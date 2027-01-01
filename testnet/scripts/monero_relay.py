#!/usr/bin/env python3
"""A relay before a regtest monerod that can make Monero stand still: the daemon still answers, and its height does not move.

  python3 testnet/scripts/monero_relay.py --listen PORT --to http://127.0.0.1:PORT --flag FILE

Every request goes to monerod and its answer comes back. While the flag file names a time still to come ({"until": seconds since 1970}), a
`submit_block` is not passed on and the caller is told the block was not accepted. A miner of AGC goes on from the same Monero template, which is what a
real stall of Monero looks like to it. The stall ends at the named time by itself, so it does not depend on the tool that started it. It listens on
127.0.0.1 only. [CANDIDATE]
"""
from __future__ import annotations

import argparse
import json
import sys
import time
import urllib.error
import urllib.request
from http.server import BaseHTTPRequestHandler, ThreadingHTTPServer
from pathlib import Path

SUBMITS = ("submit_block", "submitblock")


def stalled(flag: Path, now: float) -> bool:
    try:
        return now < float(json.loads(flag.read_text())["until"])
    except (OSError, ValueError, KeyError, TypeError):
        return False


def refused(body: bytes) -> dict | None:
    """The answer to a block submission while Monero stands still, or None for any other request."""
    try:
        request = json.loads(body)
        if request.get("method") not in SUBMITS:
            return None
    except (ValueError, AttributeError):
        return None
    return {"jsonrpc": "2.0", "id": request.get("id"), "error": {"code": -7, "message": "Block not accepted"}}


def server(listen: int, to: str, flag: Path, clock=time.time) -> ThreadingHTTPServer:
    class Handler(BaseHTTPRequestHandler):
        def log_message(self, *args) -> None:      # a line a request would grow a log for two days
            pass

        def send(self, code: int, body: bytes) -> None:
            self.send_response(code)
            self.send_header("Content-Type", "application/json")
            self.send_header("Content-Length", str(len(body)))
            self.end_headers()
            self.wfile.write(body)

        def do_GET(self) -> None:
            self.forward(None)

        def do_POST(self) -> None:
            body = self.rfile.read(int(self.headers.get("Content-Length") or 0))
            answer = refused(body) if stalled(flag, clock()) else None
            if answer:
                self.send(200, json.dumps(answer).encode())
            else:
                self.forward(body)

        def forward(self, body: bytes | None) -> None:
            request = urllib.request.Request(to + self.path, data=body, headers={"Content-Type": "application/json"})
            try:
                with urllib.request.urlopen(request, timeout=60) as r:
                    code, out = r.status, r.read()
            except urllib.error.HTTPError as e:
                code, out = e.code, e.read()
            except OSError:
                code, out = 502, b""
            self.send(code, out)

    return ThreadingHTTPServer(("127.0.0.1", listen), Handler)


def main(argv: list | None = None) -> int:
    ap = argparse.ArgumentParser(description=__doc__, formatter_class=argparse.RawDescriptionHelpFormatter)
    ap.add_argument("--listen", type=int, required=True)
    ap.add_argument("--to", required=True)
    ap.add_argument("--flag", type=Path, required=True)
    a = ap.parse_args(argv)
    server(a.listen, a.to.rstrip("/"), a.flag).serve_forever()
    return 0


if __name__ == "__main__":
    sys.exit(main())
