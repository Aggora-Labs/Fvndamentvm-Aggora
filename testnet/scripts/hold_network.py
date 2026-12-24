"""Keep a leg's network up while another process still reads it. `AGC_HOLD_NETWORK` names a file; while that file exists, a teardown waits, for at most the
number of seconds written in it. `restart_poison_legs.py` uses it: the attack tools stop their network when they end, often before the restarted node was read.

And give a leg's victim a past worth restoring. A node saves a peer as an anchor once it has held a connection it dialled for 10 minutes
(`agc_anchors.rs`, `MIN_UPTIME`), and as proven once blocks that peer served in a sync were applied (`agc_peer_sync.rs`). `AGC_WAIT_FOR_A_HISTORY` is the
number of seconds a setup may wait for both to be on the victim's disk before the attack starts."""
from __future__ import annotations

import os
import time
from pathlib import Path

HOLD_ENV = "AGC_HOLD_NETWORK"
HISTORY_ENV = "AGC_WAIT_FOR_A_HISTORY"
KEPT: list = []           # attack processes that go on after their report (`--keep-attacking`), until the hold is over
FILE_WAIT_S = 15.0        # an attack can be over before the watcher has seen it: with one kept, its file is waited for


def wanted() -> bool:
    return bool(os.environ.get(HOLD_ENV))


def end_kept() -> None:
    while KEPT:
        p = KEPT.pop()
        p.kill()
        p.wait(timeout=30)


def hold_network(poll_s: float = 1.0) -> float:
    """Wait while the file is there, then end the attacks that were kept up; the seconds waited. Without the variable or the file it returns at once."""
    try:
        return _wait_for_the_file(poll_s)
    finally:
        end_kept()


def _wait_for_the_file(poll_s: float) -> float:
    named, start = os.environ.get(HOLD_ENV), time.monotonic()
    if not named:
        return 0.0
    path = Path(named)
    while KEPT and not path.exists() and time.monotonic() - start < FILE_WAIT_S:
        time.sleep(min(poll_s, 0.5))
    try:
        limit = float(path.read_text())
    except (OSError, ValueError):
        return 0.0
    while path.exists() and time.monotonic() - start < limit:
        time.sleep(poll_s)
    return round(time.monotonic() - start, 1)


def history_wanted_s() -> float:
    return float(os.environ.get(HISTORY_ENV) or 0)


def saved_history(data_dir: Path) -> tuple[int, int]:
    """(anchors, proven peers) in the two files the node keeps in its data directory. A file that is missing or not one of ours counts as none."""
    def read(name: str, magic: bytes, at: int, size: int) -> int:
        try:
            b = (data_dir / name).read_bytes()
        except OSError:
            return 0
        return int.from_bytes(b[at:at + size], "little") if b.startswith(magic) and len(b) >= at + size else 0
    # magic 8, version 1, network 1, key length 1; then the anchors' count (1 byte), or the time saved (8 bytes) and the count of proven peers (4 bytes)
    return read("agc_anchors.dat", b"AGC-ANCH", 11, 1), read("agc_standing.dat", b"AGC-STND", 19, 4)


def wait_for_a_proven_peer(data_dir: Path, limit_s: float, poll_s: float = 5.0) -> int:
    """Wait until the node has saved at least one proven peer. How many it saved; 0 when `limit_s` passes first."""
    end = time.monotonic() + limit_s
    while True:
        proven = saved_history(data_dir)[1]
        if proven or time.monotonic() >= end:
            return proven
        time.sleep(poll_s)


def wait_for_a_history(data_dir: Path, limit_s: float, poll_s: float = 5.0, still=lambda: True) -> dict | None:
    """Wait until the node has saved at least one anchor and one proven peer; None when `limit_s` passes first, or as soon as `still()` is false:
    what the node needs to earn them is gone."""
    start = time.monotonic()
    while True:
        anchors, proven = saved_history(data_dir)
        waited = round(time.monotonic() - start, 1)
        if anchors and proven:
            return {"anchors": anchors, "proven": proven, "waited_s": waited}
        if waited >= limit_s or not still():
            return None
        time.sleep(poll_s)
