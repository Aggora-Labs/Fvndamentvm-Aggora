"""Integer port of Tari v6.0.0 `LinearWeightedMovingAverage::raw_difficulty` for one algorithm with the
same-algorithm backoff disabled (every modifier = 1). Source: base_layer/core/src/proof_of_work/lwma_diff.rs
(commit 97aa59e). Used (a) to check that the node's difficulty is a pure function of AGC's own header
timestamps, and (b) to simulate epochs far beyond what a wall-clock run can measure."""
import datetime

M = 32                      # MAX_POW_BACKOFF_MODIFIER
RATIO = 6                   # LWMA_MAX_BLOCK_TIME_RATIO
import os
WINDOW = int(os.environ.get('AGC_W', 90))  # Story 1.25: 90 at 60 s; AGC_W=45 reproduces D-21's 120 s record.                 # TIP004_DIFFICULTY_BLOCK_WINDOW -> the deque holds WINDOW + 1 entries
MAX_DIFFICULTY = (2**64 - 1) // 1024   # the scratch patch's max_difficulty: u64::MAX / 1024
GENESIS_TS = int(datetime.datetime(2024, 2, 20, 6, 1, 0, tzinfo=datetime.timezone.utc).timestamp())


def raw_difficulty(entries, target_time):
    """entries: list of (timestamp, target_difficulty), oldest first. Returns int or None."""
    if len(entries) <= 1:
        return None
    n = len(entries) - 1
    diff_sum = sum(d for _, d in entries[1:])
    ave = diff_sum // n
    prev = entries[0][0]
    max_scaled = target_time * RATIO * M
    max_raw = max_scaled * M
    weighted = 0
    for i, (ts, _) in enumerate(entries[1:]):
        this = ts if ts > prev else prev + 1
        raw = min(this - prev, max_raw)
        prev = this
        scaled = min(raw * M, max_scaled)          # modifier 1: adjusted == target
        weighted += scaled * (i + 1)
    k = n * (n + 1) * target_time * M // 2
    return ave * k // weighted


def next_target(entries, target_time, mn, mx):
    r = raw_difficulty(entries, target_time)
    if r is None or r < 1:
        r = mn
    return max(mn, min(mx, r))
