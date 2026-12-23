"""Keep a leg's network up while another process still reads it. `AGC_HOLD_NETWORK` names a file; while that file exists, a teardown waits, for at most the
number of seconds written in it. `restart_poison_legs.py` uses it: the attack tools stop their network when they end, often before the restarted node was read."""
from __future__ import annotations

import os
import time
from pathlib import Path

HOLD_ENV = "AGC_HOLD_NETWORK"


def hold_network(poll_s: float = 1.0) -> float:
    """Wait while the file is there; the seconds waited. Without the variable or the file it returns at once."""
    named, start = os.environ.get(HOLD_ENV), time.monotonic()
    if not named:
        return 0.0
    path = Path(named)
    try:
        limit = float(path.read_text())
    except (OSError, ValueError):
        return 0.0
    while path.exists() and time.monotonic() - start < limit:
        time.sleep(poll_s)
    return round(time.monotonic() - start, 1)
