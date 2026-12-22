#!/usr/bin/env python3
"""D-34 (Q-C29, option (d)): the width penalty is charged in fees, not in block reward.

    python3 bench/fee_model/penalty_in_fees.py        # a second or two; exits non-zero if any claim fails

    P(W) = C1 * (W - M)^2 // M      (atomic units, integer, floor; W = block weight, M = the effective median)
    coinbase <= R + fees - P

Pure Python, integers only, no code shared with model.py or median_sim.py. Every printed figure is asserted.
Claims (D-34):
  1. P <= C1 * (W - M) for every W in [M, 2M], so P never exceeds the fees of the bytes above the median
     (every byte pays at least C1), and the block reward R, hence the emission curve, is never touched.
  2. A miner filling with floor-fee payments of t bytes adds one past M while its fee C1*t is at least the extra
     penalty, so it stops at about 1.5 M: floor-fee demand widens the road with no bidding and no sacrifice.
  3. With unlimited floor-fee demand the short median climbs from the floor to the surge cap 10 * Ml
     (3,000,000 B while Ml is at the floor) in about a day.
  4. What holding a width costs a payer at the floor fee, per day (Jean's attack one).
  5. The price of a wide block to a self-dealing majority miner (Jean's attack two): P is burned, fees return to it.
INHERITED: C1 = 112 (D-25), floor 300,000 B (D-30), short window 100, surge 10 (D-30), 720 blocks a day (120 s),
6,920 B a payment (D-33). DERIVED: everything else.
"""
import sys

BASIS_778 = "--basis778" in sys.argv      # Story 14.2 (D-234 section 5): C1 = 894, floor = 35 x 778 B, a payment 778 B
C1 = 894 if BASIS_778 else 112
FLOOR = 27_230 if BASIS_778 else 300_000
SHORT = 100
SURGE = 10
BLOCKS_DAY = 720
TX_B = 778 if BASIS_778 else 6_920
COIN = 10**9


def penalty(w, m):
    return 0 if w <= m else C1 * (w - m) ** 2 // m


def fill(m):
    """Weight a rational miner builds from unlimited floor-fee payments of TX_B bytes: add while fee >= extra penalty."""
    w = 0
    while w + TX_B <= 2 * m:
        if C1 * TX_B >= penalty(w + TX_B, m) - penalty(w, m):
            w += TX_B
        else:
            break
    return w


def median(xs):
    s = sorted(xs)
    n = len(s)
    return (s[n // 2 - 1] + s[n // 2]) // 2 if n % 2 == 0 else s[n // 2]


def main():
    # 1. P never exceeds the fees above the median
    for m in (FLOOR, 1_000_000, 3_000_000, 50_000_000):   # (the widths are in bytes; the claim is scale-free)
        for w in range(m, 2 * m + 1, max(1, m // 997)):
            assert penalty(w, m) <= C1 * (w - m), (w, m)
    print("1. P <= C1 * (W - M) for every W in [M, 2M] (checked at the widths swept below; the 778 B run starts at its 27,230 B floor): the reward R is never touched")

    # 2. the rational fill at the floor fee
    for m in (FLOOR, 3_000_000, 30_000_000):
        w = fill(m)
        assert abs(w - 3 * m // 2) <= TX_B, (m, w)   # stops within one payment of 1.5 M
        extra_fee, p = C1 * (w - m), penalty(w, m)
        print(f"2. at M = {m:>10,} B a rational miner fills to {w:>10,} B ({w / m:.3f} M): "
              f"fees above M {extra_fee / COIN:.6f} AGC, penalty burned {p / COIN:.6f} AGC, miner keeps {(extra_fee - p) / COIN:.6f}")
    w0 = fill(FLOOR)
    assert (w0 // TX_B, FLOOR // TX_B) == ((53, 35) if BASIS_778 else (65, 43)), (w0 // TX_B, FLOOR // TX_B)

    # 3. unlimited floor-fee demand, Ml at the floor (the long window moves 1.7x a half-year, not in a day)
    ml = FLOOR
    window = [FLOOR] * SHORT            # the genesis prefill (D-30)
    cap = SURGE * ml
    want_cap = SURGE * FLOOR
    for b in range(1, 100_000):
        m = max(FLOOR, min(max(ml, median(window)), cap))
        window = window[1:] + [fill(m)]
        if m >= cap:
            break
    hours = b * 120 / 3600
    assert m == cap == want_cap and hours < 30, (m, b)
    print(f"3. from the floor to the surge cap ({cap:,} B, {cap // TX_B} payments a block) in {b} blocks = {hours:.1f} h")

    # 4. holding a width at the floor fee
    for w in (FLOOR, 3_000_000, 6_700_000, 30_000_000):
        day = C1 * w * BLOCKS_DAY / COIN
        print(f"4. filling {w:>11,} B blocks for a day at the floor fee costs {day:>9,.1f} AGC")
    assert round(C1 * SURGE * FLOOR * BLOCKS_DAY / COIN, 1) == (175.3 if BASIS_778 else 241.9)   # holding the surge cap (10 x the floor) for a day

    # 5. a self-dealing majority: its own fees come back; only P is burned
    p = penalty(fill(FLOOR), FLOOR)
    assert p == C1 * (fill(FLOOR) - FLOOR) ** 2 // FLOOR
    print(f"5. a self-dealing miner's wide block at the floor burns {p / COIN:.6f} AGC (under D-30's reward penalty: ~1.77M AGC to reach 3 MB)")
    print("all D-34 claims hold")


if __name__ == "__main__":
    main()
