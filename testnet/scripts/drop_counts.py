#!/usr/bin/env python3
"""Story 16.30's drop counters, read for liveness check L6 (Story 16.31). The node's health route `GetAgcChainHealth` (gRPC only) carries every counter, zeros
included; no tool prints it, so this is one unary call with `curl` (HTTP/2) and the two protobuf fields it needs. No dependency beyond the standard library."""
from __future__ import annotations

import os
import re
import subprocess
import tempfile
import time

PATH = "/tari.rpc.BaseNode/GetAgcChainHealth"
FIELDS = {"counted_since": 7, "drop_counts": 10}
# gRPC status codes this reader tells apart
OK, PERMISSION_DENIED, BUSY, UNAVAILABLE = "0", "7", "8", "14"


class NotAllowed(Exception):
    """The node refuses the route: the network was configured without it. A fault of the harness, never `not available`."""


def _varint(b: bytes, i: int) -> tuple[int, int]:
    v = shift = 0
    while True:
        v |= (b[i] & 0x7F) << shift
        i += 1
        if not b[i - 1] & 0x80:
            return v, i
        shift += 7


def _fields(b: bytes):
    i = 0
    while i < len(b):
        key, i = _varint(b, i)
        number, wire = key >> 3, key & 7
        if wire == 0:
            value, i = _varint(b, i)
        elif wire == 2:
            n, i = _varint(b, i)
            value, i = b[i:i + n], i + n
        elif wire in (1, 5):
            n = 8 if wire == 1 else 4
            value, i = b[i:i + n], i + n
        else:
            raise ValueError(f"unknown protobuf wire type {wire}")
        yield number, value


def parse_health(frame: bytes) -> dict | None:
    """{"since": unix seconds or None, "counts": {counter: n}} of one gRPC response frame, or None when the node sends no counter at all (older than Story 16.30)."""
    n = int.from_bytes(frame[1:5], "big")
    since, counts = None, {}
    for number, value in _fields(frame[5:5 + n]):
        if number == FIELDS["counted_since"]:
            since = value
        elif number == FIELDS["drop_counts"]:
            entry = dict(_fields(value))
            counts[entry.get(1, b"").decode()] = entry.get(2, 0)
    return {"since": since, "counts": counts} if counts else None


def call(addr: str, run=subprocess.run) -> tuple[str | None, bytes]:
    """(grpc-status or None when nothing answered, the response body)."""
    with tempfile.TemporaryDirectory() as d:
        head, body = os.path.join(d, "head"), os.path.join(d, "body")
        r = run(["curl", "-s", "-m", "10", "--http2-prior-knowledge", "-H", "content-type: application/grpc", "-H", "te: trailers", "--data-binary", "@-",
                 "-D", head, "-o", body, f"http://{addr}{PATH}"], input=bytes(5), capture_output=True)
        if r.returncode != 0 or not os.path.exists(head):
            return None, b""
        with open(head, encoding="latin-1") as f:
            found = re.findall(r"(?im)^grpc-status:\s*(\d+)", f.read())
        data = b""
        if os.path.exists(body):
            with open(body, "rb") as f:
                data = f.read()
        return (found[-1] if found else None), data


def read(addr: str, run=subprocess.run, tries: int = 3, pause: float = 1.0) -> dict | None:
    """The node's counters since its start, or None only when it does not answer (after `tries`) or is too old to have them."""
    for attempt in range(tries):
        status, body = call(addr, run)
        if status == PERMISSION_DENIED:
            raise NotAllowed(f"{addr}: GetAgcChainHealth is not allowed: `get_agc_chain_health` must be in grpc_server_allow_methods (up.sh writes it; restart the network)")
        if status == OK:
            return parse_health(body)
        if status not in (None, BUSY, UNAVAILABLE):
            return None             # e.g. 12: the node has no such route
        if attempt + 1 < tries:
            time.sleep(pause)
    return None


# the node's own warning, at the first drop of a reason and then rate-limited; `cumulative` counts from the node's start
WARNING = re.compile(r"agc::drops[^\n]*?\s([a-z_]+\.[a-z_]+): \d+ since the last warning \(cumulative (\d+)\)")


def since_mark(now: dict, mark: dict | None, log: str | None) -> tuple[dict[str, int], bool]:
    """(counter -> how much it moved since the leg's mark, did the node restart). No mark (not answering then): everything since the node's start. A restarted
    node: its new process's counts, and for what the old process dropped during the leg, what its log warned (a lower bound), added."""
    counts = now["counts"]
    base = (mark or {}).get("counts", {})
    restarted = bool(mark) and (now["since"] != mark["since"] or any(counts.get(k, 0) < v for k, v in base.items()))
    if not restarted:
        return {k: v - base.get(k, 0) for k, v in counts.items()}, False
    warned: dict[str, list[int]] = {}       # per counter, the highest `cumulative` of each process in the log: it starts again when a process does
    for name, total in WARNING.findall(log or ""):
        seen = warned.setdefault(name, [])
        if seen and int(total) > seen[-1]:
            seen[-1] = int(total)
        else:
            seen.append(int(total))
    out = dict(counts)
    for name, seen in warned.items():
        now_count = counts.get(name, 0)
        old = seen[:-1] if now_count and seen[-1] <= now_count else seen       # the last is the new process's, already in `counts`
        if old:
            out[name] = now_count + sum(old) - min(base.get(name, 0), old[0])
    return out, True
