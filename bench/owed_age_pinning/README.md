# bench/owed_age_pinning: how often does a published `(owed, age)` pin an amount?

Story 16.9 (T6). `[CANDIDATE]`, a measurement and not a ruling: **K-2 (a spend publishes its amount's demurrage and holding time) and I-7 stay as
accepted**, and nothing here changes what is published. Nothing clears I-9.

**Definition.** A published `owed` is consistent with an interval of amounts (`owed` is monotone in the amount, and one value corresponds to many base
units when the fraction owed is small). **"Pins" means the interval is narrower than 0.01 AGC (10,000,000 base units).** The interval is found by exact
integer arithmetic and checked against `phase1_math::owed` at both ends and just outside them; `k` is the frozen table `reference/phase1-math/k_table.bin`,
never a float and never re-derived.

| file | what it is |
|---|---|
| `src/main.rs` | (a) the model table for ages 0, 1, 2, 10, 100, 1,000 and 7,909 and amounts 0.001 to 1,000,000 AGC, and the widest interval at any age; (b) with a tuples file, how many recorded pairs pin |
| `collect_tuples.py` | finds every JSON object with both `owed` and `age` under `testnet/results/` and writes `owed,age,source` rows (no arithmetic) |

## How to re-run

```
python3 collect_tuples.py > tuples.csv     # (b)'s input; "# N pairs" on stderr
cargo run --release -- tuples.csv          # (a) and (b);  `cargo run --release` alone prints (a) and says (b) was NOT MEASURED ON TRAFFIC
```

## Result (2026-11-15, the frozen table, 43 recorded pairs)

* **(a) Model.** At age 1 the interval is **200 base units** wide (0.0000002 AGC) at every amount from 0.001 to 1,000,000 AGC; age 2: 101; age 10: 20 to 21;
  age 100: 2 to 3; age 1,000 and 7,909: 1 (the amount is exactly determined). **42 of the 49 table cells pin; the 7 that do not are age 0, where `owed` is 0
  whatever the amount.** The widest interval at any age from 1 to 7,909 is 200 base units (age 1). So a published `(owed, age)` pins the amount to well below
  the 0.01 AGC line in every case except age 0.
* **(b) Traffic.** The recorded `(owed, age)` pairs under `testnet/results/` (43 objects across the Mechanism 2, 3 and MVP-acceptance legs of the private
  ten-node network; repeated runs of the same leg are counted again): **43 of 43 pin; 0 are age 0; 0 are values `owed()` cannot take.** The denominator is
  those 43 recorded pairs from a handful of scripted spends, not traffic: **no claim about mainnet usage or any other network.**
