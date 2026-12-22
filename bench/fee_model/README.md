# `bench/fee_model/` — Story 1.7 (Q-C4): the price per byte, the width of a block, and what spam costs

**Findings: [`../../docs/fees.md`](../../docs/fees.md)** (`[DECIDED]` D-25, D-30, D-31; not yet a genesis constant: Jean's review is owed and Q-C29 is open). This is how to re-run it. Nothing here is AGC code.

```
python3 bench/fee_model/model.py                                      # the tables of docs/fees.md §1-§4.3 and §7, then §12: assertions on the figures fees.md quotes
python3 bench/fee_model/median_sim.py --check                          # assertions on the median-rule figures (§2.3's 4.5 years, §4.4, F-4, F-5) and D-31's table (~40 s)
python3 bench/fee_model/basis_778.py                                   # Story 14.2: C1, the ceiling, the floor on the 778 B payment; the I-10 table; docs/fees.md §9 and the junk-defence budgets agree
python3 bench/fee_model/basis_778.py --mutants                         # Story 14.2: C1 / ceiling / floor / payment size each changed by one unit go RED (~30 s)
python3 bench/fee_model/median_sim.py --basis778 --years 6 10          # Story 14.2: the median rule on the 778 B basis (also: penalty_in_fees.py --basis778, jean_attacks.py --basis778)
python3 bench/fee_model/median_sim.py 10                              # §4.4: surge 10, both attacker paths, to year 5
python3 bench/fee_model/median_sim.py 3 --basis778 --years 6.5       # Story 17.28: the code's factor 3 on the 778 B basis (the ceiling at block 2,890,802, 5.5 years)
python3 bench/fee_model/median_sim.py 5 20 50                         # the surge factor's sensitivity
python3 bench/fee_model/median_sim.py --no-prefill 10 --years 0.02    # the genesis prefill removed (D-30 item 1)
python3 bench/fee_model/median_sim.py --median lower --state 288 10   # D-30/D-31's own convention and 288 B a payment
```

```
python3 bench/fee_model/h8_sim.py --check                              # Story 17.10 (H-8): the code's rule as built (the penalty burned from fees); asserts constants = lib.rs, the rule = the Rust, and fees.md 4.4's figures
python3 bench/fee_model/h8_sim.py                                      # B3's three options by share (100/50/25 %); --sweep for the share threshold; --honest-floor for honest blocks at the floor
```
**`h8_sim.py`** (Story 17.10, DW-869) is the CURRENT model of what a mining majority pays to widen blocks; `median_sim.py` below models D-30's forfeited reward, a rule the code does not enforce, and is kept as the dated record of that basis (historical).
Results: `testnet/results/story-17-10/`.

Pure Python 3, no dependencies; each run takes a few seconds.

**`model.py`** prints: the price from f and the ceiling; the ceiling against the 1B-wallet load; what each block width carries; the cost of filling every block for a day at each width; what one transaction costs a node
per resource; the self-dealing miner's net cost by transactions above the median; what a majority miner pays to widen; **whether the floor fee pays a miner to exceed the median (fees.md F-1), with Monero's own fee
floor beside it and what a higher floor would carry**; an ordinary payment as a share of what it pays; fee income against the block reward by scale; and the sensitivity to the transaction size.

**`median_sim.py`** runs Monero's median width rule (read in `aggora-coin@b4dbe48`, `node/monero/src/cryptonote_core/blockchain.cpp:4699-4788`) against one miner that mines every block, on two paths: `max` (D-30/D-31:
`W = min(2M, ceiling)` every block, the fastest path, at the full reward penalty) and `cheap` (`2M` only until M reaches the surge cap, then `W = M`, penalty-free). It counts the reward each path forfeits. With
`--median lower --state 288` it reproduces D-31's table within 5% (0.073 / 0.284 / 0.894 / 6.97 TB at the ends of years 1, 2, 3, 5 against D-31's 0.07 / 0.29 / 0.9 / 7.0, which D-31 printed to one or two figures).
`--check` asserts these and every other figure `fees.md` §4.4, F-4 and F-5 quote from it.

Every input is tagged in the scripts: `INHERITED` (a frozen decision in `docs/`), `MEASURED` (a figure `docs/` already records from a run), `DERIVED` (arithmetic), `ASSUMED` (a judgement). **The `ASSUMED` inputs that
move the answer are the node cost** (`design.md` §9 says ~$300 a node-month, `archive/experiments/money-flow/cost_1B.py` uses EUR 57.30-150; the fee in dollars cannot be stated until AGC has a price, which is why the price is anchored to the
permanent 600 AGC-per-block tail) **and the attacker's share** (`median_sim.py` mines every block; a 51% miner is ~2x slower on the long window).

⚠️ Research-grade. The transaction is 8,392 B on the test circuit's 8,000 B proof (D-32), which is not `circuits/payment`'s; Story 1.12 confirms the basis at the freeze. Nothing here is a genesis constant until the founder freezes it.

**Heiko's review (2026-09-27, `docs/fees.md` §5.1):** `heiko_f1.py` re-derives F-1 independently (`python3 bench/fee_model/heiko_f1.py`, instant); `heiko_ml_trap.py --table` shows why `Ml` must be the *floored* long-term median (`python3 bench/fee_model/heiko_ml_trap.py --table`, ~15 s). Neither shares code with `model.py` or `median_sim.py`.

**Jean's review (2026-09-27, `docs/fees.md` §5.2):** `jean_attacks.py` prices the attacks in `fees.md` §5.2 (`python3 bench/fee_model/jean_attacks.py`, ~1 s; `--poison` adds the H-4 poison-pill run, ~4 min). It shares no code with `model.py` or `median_sim.py`. Its dollar figures use `archive/experiments/money-flow/cost_1B.py`'s `[ASSUMED]` prices.

**Story 14.2 (D-234 §5, DW-710): the 778 B basis.** `model.py` §§1-12 and the default runs above stay on the 8,392 B basis `docs/fees.md` §§1-8 quote (the code prices 6,920 B until Story 14.8). `basis_778.py` derives C1 = 894, the ceiling 2²⁶ B and the floor 27,230 B from D-25's formula, asserts that `docs/fees.md` §9, `junk_defence.rs` and `reference/phase1-math/src/lib.rs` agree with it, and makes each constant's one-unit mutant go RED. `median_sim.py --check` asserts the 778 B median-rule figures after the old ones.
