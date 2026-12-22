#!/usr/bin/env python3
"""Story 19.2e, line L11: a second implementation of aserti3-2d on Python's unbounded integers, written from the pseudo-code of the
specification (https://upgradespecs.bitcoincashnode.org/2020-11-15-asert/, version 0.6), not from the lab's Rust. `[CANDIDATE]` `[SIMULATION]`.

Independence is limited: one author wrote both this and the Rust, with the specification and the reference script both read.

stdin, one input a line; stdout, one hex integer a line:
  t <anchor target, hex> <time_delta> <height_delta> <ideal_block_time> <halflife> <max target, hex>
      the next TARGET as an integer, before the compact (nBits) encoding.
  d <anchor difficulty> <seconds ahead of schedule> <halflife> <min> <max>
      the same arithmetic on a DIFFICULTY, which rises when the chain is ahead: difficulty * 2^(ahead / halflife).
"""
import sys

RADIX = 65536


def trunc_div(a, b):
    q = abs(a) // abs(b)
    return q if (a < 0) == (b < 0) else -q


def scale(value, exponent):
    """value * 2^(exponent / RADIX), by the specification's shifts and cubic. None: it left every bound upwards."""
    num_shifts = exponent >> 16
    x = exponent - num_shifts * RADIX
    factor = ((195766423245049 * x + 971821376 * x ** 2 + 5127 * x ** 3 + 2 ** 47) >> 48) + RADIX
    result = value * factor
    if num_shifts < 0:
        result >>= -num_shifts
    else:
        if num_shifts > 600:
            return None
        result <<= num_shifts
    return result >> 16


def main():
    for line in sys.stdin:
        f = line.split()
        if f[0] == "t":
            anchor, max_target = int(f[1], 16), int(f[6], 16)
            time_delta, height_delta, ideal, halflife = (int(v) for v in f[2:6])
            exponent = trunc_div((time_delta - ideal * (height_delta + 1)) * RADIX, halflife)
            out = scale(anchor, exponent)
            if out is None or out > max_target:
                out = max_target
            elif out == 0:
                out = 1
        else:
            d0, ahead, halflife, low, high = (int(v) for v in f[1:6])
            out = scale(d0, trunc_div(ahead * RADIX, halflife))
            out = high if out is None else max(low, min(out, high))
        print("%x" % out)


if __name__ == "__main__":
    main()
