#!/usr/bin/env python3
# Independent implementation of asert_difficulty(d0, ahead_secs, tau, min, max),
# written from the "THE FORM" paragraph (form.txt) alone. No other implementation
# was read. Python big integers only; no floats.
#
# Usage: asert_diff_independent.py GRID_FILE OUTPUT_FILE
import sys


def trunc_div(a, b):
    """Integer division truncating toward zero."""
    q = abs(a) // abs(b)
    return -q if (a < 0) != (b < 0) else q


def asert_difficulty(d0, ahead_secs, tau, lo, hi):
    exponent = trunc_div(ahead_secs * 65536, tau)
    # Integer part is a floor shift, so the fraction x lies in [0, 65536).
    shift = exponent >> 16
    x = exponent & 0xFFFF
    # factor is 2^(x/65536) in 16.16 fixed point; the leading "1" is 65536.
    factor = 65536 + (
        (195766423245049 * x + 971821376 * x**2 + 5127 * x**3 + (1 << 47)) >> 48
    )
    # Ahead of schedule (positive) raises the difficulty. The shift is applied
    # to the full product before the 16 fraction bits are removed.
    product = d0 * factor
    net = shift - 16
    result = product << net if net >= 0 else product >> -net
    # Saturate at max, then never under min.
    return max(min(result, hi), lo)


def main():
    grid_path, out_path = sys.argv[1], sys.argv[2]
    results = []
    with open(grid_path) as f:
        for line in f:
            line = line.strip()
            if not line or line.startswith("#"):
                continue
            d0, ahead, tau, lo, hi = (int(v) for v in line.split())
            results.append(asert_difficulty(d0, ahead, tau, lo, hi))
    with open(out_path, "w") as f:
        f.write("# asert_difficulty outputs, independent implementation, one per grid row\n")
        for r in results:
            f.write("%d\n" % r)
    print(len(results), "rows")


if __name__ == "__main__":
    main()
