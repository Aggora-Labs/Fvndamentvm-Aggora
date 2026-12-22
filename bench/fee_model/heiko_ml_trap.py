#!/usr/bin/env python3
# DATED RECORD OF THE 120 s WORLD (Story 1.25, D-805): every block count here (262,800 a year, 720 a day, the 100 and 262,800 windows, 600 AGC tail) and the figures this
# script asserts are docs/fees.md sections 4-5 as derived at the 120 s target on the 8,392 B basis. AGC's target is 60 s: its figures are `median_sim.py --check`
# (`set_world(60)`) and `basis_778.py`. Do not re-value this file; it would no longer reproduce the record it asserts.
"""Heiko (docs/fees.md §5.1, H-4): does the long-term median decay in a quiet chain if Ml is the RAW median (no floor inside), and does it not if it is
Monero's floored 'effective' median?  Integers throughout.  Long window N = 262,800 (D-31), prefill = N entries of 300,000 (D-30 C8).
Clamp (Monero blockchain.cpp:4708-4713): lw = max(W, Ml*10//17); lw = min(lw, Ml + Ml*7//10).  Median = epee::median (even N: mean of
the two middle values).  Every block weighs W_QUIET.  Monero uses Ml_eff = max(300000, raw median) for the clamp and the surge cap
(blockchain.cpp:4712, 4753, 4764); the question is what a spec that says only 'Ml' gets."""
N = 262_800
FLOOR = 300_000
SURGE = 10


def mid(a, b):
    return (a // 2) + (b // 2) + ((a - 2 * (a // 2)) + (b - 2 * (b // 2))) // 2


def run(floored, w_quiet, years):
    buf = [FLOOR] * N            # the prefill; oldest at index head
    head = 0
    blocks = int(years * 365 * 720)
    rows = []

    def med():
        # in this regime new entries never exceed the entries they displace, so the window is sorted with the oldest largest:
        # the median is the mean of the entries N/2-1 and N/2 from the oldest.  (Cross-checked with sorted() below.)
        return mid(buf[(head + N // 2 - 1) % N], buf[(head + N // 2) % N])

    for t in range(blocks):
        raw = med()
        ml = max(FLOOR, raw) if floored else raw
        lw = min(max(w_quiet, ml * 10 // 17), ml + ml * 7 // 10)
        buf[head] = lw
        head = (head + 1) % N
        if t % (720 * 365 // 2) == 0 or t == blocks - 1:
            raw2 = med()
            ml2 = max(FLOOR, raw2) if floored else raw2
            rows.append((t / (720 * 365), raw2, ml2, SURGE * ml2))
    # cross-check the shortcut against a real sorted median on the final window
    s = sorted(buf)
    assert mid(s[N // 2 - 1], s[N // 2]) == med(), "monotone-window shortcut disagrees with sorted()"
    return rows


for w_quiet, label in ((50_000, "quiet chain: every block 50,000 B (about 6 payments)"),):
    print(f"== {label}; window {N:,} blocks; prefill {FLOOR:,} B; surge factor {SURGE}")
    for floored in (False, True):
        print(f"  Ml = {'FLOORED, as Monero (max(300000, raw))' if floored else 'RAW median (D-30 text read literally)'}")
        print(f"    {'year':>5} {'raw median':>11} {'Ml used':>10} {'surge cap 10*Ml':>16}   can the width ever leave the floor? (needs 10*Ml > 300,000)")
        for y, raw, ml, cap in run(floored, w_quiet, 6):
            print(f"    {y:5.1f} {raw:11,} {ml:10,} {cap:16,}   {'yes' if cap > FLOOR else 'NO: trapped at the floor'}")


if __name__ == "__main__" and len(__import__("sys").argv) > 1 and __import__("sys").argv[1] == "--table":
    print("\nQuiet chain, every block the same weight W: raw Ml (the D-30 prose read literally) against floored Ml (Monero; median_sim.py:70).")
    print(f"{'W (B)':>8} {'~payments/block':>16} | {'raw Ml, year 6':>15} {'surge cap':>11} {'first year cap<=300k':>22} | {'floored: cap, year 6':>21}")
    for W in (1_500, 3_000, 10_000, 25_000, 30_000, 31_000, 50_000):
        raw = run(False, W, 6); fl = run(True, W, 6)
        first = next((f"{y:.1f}" for y, r, ml, cap in raw if cap <= FLOOR), "never")
        print(f"{W:8,} {W / 8392:16.1f} | {raw[-1][2]:15,} {raw[-1][3]:11,} {first:>22} | {fl[-1][3]:21,}")
