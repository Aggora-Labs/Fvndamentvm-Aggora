#!/usr/bin/env python3
"""Story 4.8 L0 (a), the bandwidth term: a bulk TCP transfer of N bytes, standard library only, so the SAME file runs on the host (through the shaper)
and inside the L0 containers (through tc netem; it is bind-mounted read-only at /l0). DRAFT, outside the repository; test tooling, `[CANDIDATE]`.

    serve  --bind IP --port P --log FILE      one JSON line a transfer appended to FILE (flushed); a line {"ready": ...} once it listens
    client --host IP --port P --cmd R|S --bytes N   one JSON line on stdout

The wire: the client sends a 9-byte header, the command (b"R" = the client sends N bytes to the server, the server's DOWNLOAD; b"S" = the server sends N
bytes to the client, the server's UPLOAD) and N as 8 bytes big-endian. After an R the server answers one byte (b"K") so the client can close cleanly; the
ack is never timed. Every timestamp is `time.time()` (CLOCK_REALTIME): the host and its containers share that clock, so a difference between a client
stamp and a server stamp is a measurement on ONE clock, not a cross-host offset.

    transfer_s   = (receiver's last byte) - (sender's first write)      the handshake is outside it in both paths (the shaper accepts locally)
    first_byte_s = (receiver's first byte) - (sender's first write)     ~ the one-way delay
"""
from __future__ import annotations

import argparse
import json
import socket
import struct
import sys
import time

CHUNK = 65536


def recv_exact(conn: socket.socket, n: int) -> bytes:
    buf = bytearray()
    while len(buf) < n:
        b = conn.recv(n - len(buf))
        if not b:
            raise ConnectionError(f"closed after {len(buf)} of {n} bytes")
        buf += b
    return bytes(buf)


def drain(conn: socket.socket, n: int) -> tuple[float, float, int]:
    """Read n bytes; (time of the first byte, time of the last byte, bytes)."""
    got, first = 0, None
    while got < n:
        b = conn.recv(min(CHUNK * 4, n - got))
        if not b:
            break
        if first is None:
            first = time.time()
        got += len(b)
    return (first or time.time()), time.time(), got


def pour(conn: socket.socket, n: int) -> tuple[float, float]:
    """Write n bytes; (time of the first write, time the last write returned)."""
    block = b"\xa5" * CHUNK
    t0 = time.time()
    left = n
    while left > 0:
        k = min(CHUNK, left)
        conn.sendall(block[:k])
        left -= k
    return t0, time.time()


def serve(a) -> int:
    srv = socket.socket(socket.AF_INET, socket.SOCK_STREAM)
    srv.setsockopt(socket.SOL_SOCKET, socket.SO_REUSEADDR, 1)
    srv.bind((a.bind, a.port))
    srv.listen(8)
    with open(a.log, "a") as log:
        log.write(json.dumps({"ready": time.time(), "bind": a.bind, "port": a.port}) + "\n")
        log.flush()
        while True:
            conn, peer = srv.accept()
            try:
                hdr = recv_exact(conn, 9)
                cmd, n = hdr[:1], struct.unpack(">Q", hdr[1:])[0]
                if cmd == b"R":
                    first, last, got = drain(conn, n)
                    rec = {"cmd": "R", "t_rx_first": first, "t_rx_last": last, "bytes": got, "want": n}
                    conn.sendall(b"K")
                elif cmd == b"S":
                    t0, t1 = pour(conn, n)
                    rec = {"cmd": "S", "t_tx_first": t0, "t_tx_done": t1, "bytes": n, "want": n}
                elif cmd == b"Q":
                    conn.close()
                    return 0
                else:
                    rec = {"error": f"unknown command {cmd!r}"}
            except (OSError, ConnectionError) as e:
                rec = {"error": str(e)}
            finally:
                try:
                    conn.close()
                except OSError:
                    pass
            rec["peer"] = f"{peer[0]}:{peer[1]}"
            log.write(json.dumps(rec) + "\n")
            log.flush()


def client(a) -> int:
    t_c0 = time.time()
    conn = socket.create_connection((a.host, a.port), timeout=a.timeout)
    t_c1 = time.time()
    conn.settimeout(a.timeout)
    out = {"cmd": a.cmd, "t_connect_start": t_c0, "t_connected": t_c1, "want": a.bytes}
    if a.cmd == "R":
        conn.sendall(b"R" + struct.pack(">Q", a.bytes))
        t0, t1 = pour(conn, a.bytes)
        out.update({"t_tx_first": t0, "t_tx_done": t1, "ack": recv_exact(conn, 1) == b"K"})
    elif a.cmd == "S":
        conn.sendall(b"S" + struct.pack(">Q", a.bytes))
        first, last, got = drain(conn, a.bytes)
        out.update({"t_rx_first": first, "t_rx_last": last, "bytes": got})
    else:
        conn.sendall(b"Q" + struct.pack(">Q", 0))
    conn.close()
    print(json.dumps(out), flush=True)
    return 0


def main(argv=None) -> int:
    ap = argparse.ArgumentParser(description=__doc__, formatter_class=argparse.RawDescriptionHelpFormatter)
    sub = ap.add_subparsers(dest="cmd_", required=True)
    s = sub.add_parser("serve")
    s.add_argument("--bind", default="0.0.0.0")
    s.add_argument("--port", type=int, required=True)
    s.add_argument("--log", required=True)
    c = sub.add_parser("client")
    c.add_argument("--host", required=True)
    c.add_argument("--port", type=int, required=True)
    c.add_argument("--cmd", choices=["R", "S", "Q"], required=True)
    c.add_argument("--bytes", type=int, default=2_000_000)
    c.add_argument("--timeout", type=float, default=120.0)
    a = ap.parse_args(argv)
    return serve(a) if a.cmd_ == "serve" else client(a)


if __name__ == "__main__":
    sys.exit(main())
