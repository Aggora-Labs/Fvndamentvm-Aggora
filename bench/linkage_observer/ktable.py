"""The frozen k table (D-6) and the exact demurrage arithmetic, read from `reference/phase1-math/k_table.bin`.

The table is checked against its `.sha256` file before use; a mismatch is refused (`KTableError`). `k(n)` is NEVER recomputed
as a float here (docs/design.md 4.3: the float form is exposition, never the consensus path).
"""
import hashlib
import os

SCALE = 1 << 64
COIN = 10**9
HERE = os.path.dirname(os.path.abspath(__file__))
DEFAULT_TABLE = os.path.normpath(os.path.join(HERE, "..", "..", "reference", "phase1-math", "k_table.bin"))
# The fee floor: bytes * FEE_PRICE_PER_BYTE (reference/phase1-math/src/lib.rs, D-25, Story 14.8). Story 24.7a (D-907, D-909): the sizes are those of
# node/base_layer/core/src/validation/payment/wire_pair.rs. A payment is 751 B (one input) or 793 B (two) when its flag byte is 0, and 800 B more (the handshake
# trailer) when the flag is 1: a FIRST payment to a payee, 1,551 B and 1,593 B. `SIZE_*_INPUT` and `FEE_*_INPUT` are the flag-0 figures, the steady state the
# model generates; `*_FIRST` are the flag-1 figures, and a chain read from a live network can carry either.
FEE_PRICE_PER_BYTE = 894
SIZE_ONE_INPUT = 751
SIZE_TWO_INPUT = 793
TRAILER_BYTES = 800
SIZE_ONE_INPUT_FIRST = SIZE_ONE_INPUT + TRAILER_BYTES
SIZE_TWO_INPUT_FIRST = SIZE_TWO_INPUT + TRAILER_BYTES
FEE_ONE_INPUT = FEE_PRICE_PER_BYTE * SIZE_ONE_INPUT
FEE_TWO_INPUT = FEE_PRICE_PER_BYTE * SIZE_TWO_INPUT
FEE_ONE_INPUT_FIRST = FEE_PRICE_PER_BYTE * SIZE_ONE_INPUT_FIRST
FEE_TWO_INPUT_FIRST = FEE_PRICE_PER_BYTE * SIZE_TWO_INPUT_FIRST
FEES_ALL = (FEE_ONE_INPUT, FEE_TWO_INPUT, FEE_ONE_INPUT_FIRST, FEE_TWO_INPUT_FIRST)


class KTableError(Exception):
    pass


class KTable:
    def __init__(self, entries):
        self.v = entries

    def k(self, n):
        if not isinstance(n, int) or n < 0:
            raise ValueError(f"an age must be a non-negative integer, not {n!r}")
        return self.v[min(n, len(self.v) - 1)]

    def __len__(self):
        return len(self.v)


def load_k_table(path=DEFAULT_TABLE, sha_path=None):
    """Read the table and refuse it unless its sha256 equals the one in the `.sha256` file beside it."""
    sha_path = sha_path or path + ".sha256"
    try:
        with open(path, "rb") as f:
            raw = f.read()
        with open(sha_path) as f:
            words = f.read().split()
    except OSError as e:
        raise KTableError(f"cannot read the k table or its checksum: {e}")
    want = words[0].strip().lower() if words else ""
    if len(want) != 64 or any(c not in "0123456789abcdef" for c in want):
        raise KTableError(f"the checksum file {sha_path} is empty or malformed (need a 64-hex sha256)")
    got = hashlib.sha256(raw).hexdigest()
    if got != want:
        raise KTableError(f"k table checksum mismatch: file {got}, expected {want}: refused")
    if not raw or len(raw) % 16:
        raise KTableError("k table must be a non-empty whole number of 16-byte entries")
    entries = [int.from_bytes(raw[i:i + 16], "little") for i in range(0, len(raw), 16)]
    if entries[0] != SCALE:
        raise KTableError("k table entry 0 must be exactly 2^64")
    return KTable(entries)


def owed(amount, k):
    """The minimum integer with owed * 2^64 >= amount * (2^64 - k) (phase1_math::owed)."""
    d = SCALE - k
    return -(-(amount * d) // SCALE)


def amount_interval(owed_v, k):
    """The exact set of amounts A with owed(A, k) == owed_v, as (lo, hi), or None when no amount gives it
    (or when the age carries no information: k == 2^64, owed 0 for every amount)."""
    if not isinstance(owed_v, int) or owed_v < 0:
        raise ValueError(f"owed must be a non-negative integer, not {owed_v!r}")
    d = SCALE - k
    if d == 0:
        return None
    if owed_v == 0:
        return (0, 0)
    lo = ((owed_v - 1) * SCALE) // d + 1
    hi = (owed_v * SCALE) // d
    return (lo, hi) if lo <= hi else None
