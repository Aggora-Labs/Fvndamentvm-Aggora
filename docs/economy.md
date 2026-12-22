# The AGC economy — how coins are created, where they flow, who is paid

> ✅ **FINAL — the founder's decision on the design of AGC's economy, 2026-09-18 (D-13).** *"What you have
> done is good and is exactly what is needed."* Everything on this page is decided. **Changing
> any of it reopens a final decision and needs the founder, explicitly.** The fee *price* (Q-C4), the last
> number left to set, is now decided inside the design fixed here (D-25, D-30, D-31; [`fees.md`](fees.md)); Jean's review of it and Q-C29 are still open.

> 📐 **Written 2026-09-18 by the Professor, at the founder's request.** A concise statement of AGC's
> monetary system as decided today: **D-8** (own chain, merge-mined with Monero), **D-9** (city
> zones), **D-10** (miners paid in new coins), **D-11** (emission factor 22), **D-12** (linear
> issuance, no peg) and **D-13** (this page is final); the roster is D-808's 28,414 cities with D-809's region zones (2026-11-13, landed with Story 1.24; D-806's 28,536 before it), their country amounts adjusted by D-843 (2026-11-28, landing with Story 1.26; it replaces D-809's flat 9 % country cap). Every figure is
> computed block by block from the rule. `design.md` is the authority for everything else.

## 1. The whole economy on one screen

```
                  ┌──────────────── NEW COINS ARE CREATED ────────────────┐
                  │                                                       │
     every block (60 s)                                    when a city pays for work
     to the MINER who found it                             up to its OWN amount (D-809)
     main curve → 300 AGC tail                             1,815–60,000 AGC/city/yr
                  │                                                       │
                  ▼                                                       ▼
            ┌──────────┐    payments between people    ┌────────────────────────┐
            │  miners  │ ─────────────────────────────►│      holders' wallets   │
            └──────────┘                                └────────────────────────┘
                  ▲                                         │                ▲
                  │ fees (AGC, per byte)                    │ demurrage       │ payouts
                  │ on every transaction                    │ 0.5%/month      │ (staged, 25%…100%,
                  │                                         ▼                 │  city key signs)
                  └──────────────────────────── ┌────────────────────────┐   │
                                                │  city treasuries        │───┘
                                                │  (28,414 cities)        │
                                                └────────────────────────┘
```

- **Two things create coins:** the **block reward** to miners, and the **city deposit**, minted
  when a city pays out. ⛔ **The city deposit accrues for ever on the genesis schedule unless the Foundation decides otherwise** (D-208: every 25 years it MAY set the
  next term's accrual per city, within a ceiling; see `mechanisms.md` §3). There is no sunset (D-104 and D-207 are replaced).
- **Everything else moves coins that already exist:** payments, demurrage (holder → the city
  they choose), payouts (city → the person doing the work), and fees (payer → miner).
- **No premine** (fair launch). **The first coins in existence belong to the first miner**, exactly as in Monero.
- ⛔ **A founder-directed stream DOES exist, and it is named: the Foundation** (D-66/D-67, 2026-10-08). It mints
  **3,000,000 AGC a year** — a **third** thing that creates coins, so the "two things create coins" line above is
  **three** from the day the Foundation is live — **directed by the founder as director for the lean MVP**, to fund work that
  propagates AGC. ⚠️ **This is a change from "no founder reward", which this document asserted until 2026-10-08.**
  It is **0.14%** of year-one emission, it pays demurrage at the **same 995/1000 per epoch as every holder**, and that
  decay flows **outward to 300 cities a month**, so **the director directs 3M a year on average, a saved balance may be paid out at once (the chain sets no monthly or yearly cap on Foundation payments, D-206; `docs/authority-keys.md` §3.5), and whatever the director does not pay out decays to the cities** (an idle Foundation passes the whole 3M through; D-205).

## 2. How miners are paid

AGC is **merge-mined with Monero** (D-8): Monero miners mine AGC at the same time, with the same
hashrate, and earn AGC on top of Monero. Each AGC block pays its miner:

**block reward + the fees of every transaction in the block**, all in AGC.

The block reward follows **Monero's own rule, inherited unchanged except for its speed**:

```
reward = max( (MONEY_SUPPLY − already_generated) >> 22 ,  300 AGC )
MONEY_SUPPLY = 18,446,744,073 AGC   (2⁶⁴−1 units at 9 decimals)
block target = 60 seconds          (525,600 blocks a year)
```

Each block mints **1/4,194,304 of whatever has not yet been minted**, so the reward starts high
and shrinks a little with every block, until it reaches the 300 AGC floor and stays there.
**The shift of 22 is `EMISSION_SPEED_FACTOR_PER_MINUTE = 22`** (D-11, raised from 21; Monero's rule is shift = factor − (target
minutes − 1), so at a 1-minute target the shift is the factor itself). Each +1 halves the early reward and roughly doubles how
long the main curve lasts. ⭐ **Story 1.25 (D-805, the founder: 60 s frozen once): the block target was 120 s (shift 21, 600 AGC tail,
262,800 blocks a year).** Every per-block figure halved and every per-YEAR figure is kept: each year's emission differs from
the 120 s schedule by at most 0.19 parts per million (243 AGC in year 1), asserted by `reference/phase1-math/tests/emission.rs`.

## 3. The main curve — years 1 to 23

| year | reward per block, at the start of the year (60 s blocks) | minted by miners that year | miners' total so far |
|---|---|---|---|
| 1 | **4,398 AGC** | 2.17B | 2.17B |
| 2 | 3,880 | 1.92B | 4.09B |
| 5 | 2,664 | 1.32B | 8.59B |
| 10 | 1,424 | 0.70B | 13.18B |
| 15 | 761 | 0.38B | 15.63B |
| 20 | 407 | 0.20B | 16.94B |
| **23** | **300: the tail** | 0.16B | 17.44B |

- **Half the curve is minted by year 6, 90% by year 15.** The first tail block arrives at year
  21.4, and **year 23 is the first full year of pure tail**: *"the main curve ends in year 23."*
- **The curve's lifetime total is 17.19B AGC.** It never reaches `MONEY_SUPPLY`; the 300 AGC
  floor cuts in first.
- **Why factor 22** (D-11): year-one miners get **7.3%** of everything miners will receive in
  AGC's first century, instead of 13% at factor 21. Rewards stay meaningful for longer, for later miners and for
  merge-mining pools deciding whether to include AGC.

## 4. The tail — year 23 onward, forever

**300 AGC per block, forever: 157,680,000 AGC a year**, plus fees (600 AGC a block at 120 s, the same a year).

- **Why a tail at all:** it is Monero's answer to "what pays for security once the curve is
  spent". Miners always have a reward, whatever fee income does. **The tail is a fixed amount,
  not a percentage**, so AGC's inflation *falls* over time: the tail is ~0.9% of miner supply
  in year 23 and ~0.5% by year 100 (the miners' tail alone; the sunset does not touch it).
- **Why the tail matters beyond mining:** it is the moment AGC's issuance stops being
  front-loaded, and the point at which AGC's governance question was always meant to arise
  (R-27, now at ~year 23 under D-11).

## 5. How cities are funded

**Two inflows, one outflow** (`design.md` §4–§6):

- **The zone deposit (Mechanism 1, D-9, D-808, D-809):** every roster city is entitled to a fixed annual
  amount **frozen at genesis**, set by the zone of its REGION population (its own area plus a 30 km band): Z1 60,000 · Z2 40,000 · Z3 20,000 ·
  Z4 8,000 · Z5 4,000 AGC, then adjusted by the country's population, land and GDP (D-843, 2026-11-28, landing with Story 1.26: a country's amount is scaled by a factor from World Bank inputs, a cut never reaching its first 2,000,000 AGC, and no country receives more than its ceiling, 9 % of the yearly total at most; the excess is NOT minted). Each city's amount is rounded down to whole AGC and frozen as the roster's `agc_per_year`, and that is what the chain reads. **At most 236,732,605 AGC a year** across all 28,414 cities (167 Z1, 899 Z2, 5,349 Z3, 9,219 Z4, 12,780 Z5; `mechanisms.md` §2). ⛔ The floors, the amounts, the adjustment, the ceiling, `CITY_COUNT` and `CITY_ACCRUAL_CEILING` are defined in `mechanisms.md` §2, not here. D-808/D-809 landed with Story 1.24 (2026-11-13), when the total was 229,836,200 under D-809's flat 9 % cap (D-809, replaced by D-843 on 2026-11-28); before them D-806's 28,536 cities on D-9's own-population bands totalled 289,100,000.
  ⛔ **The deposit has no end (D-208).** The genesis schedule is the default of every 25-year term; the Foundation MAY set a different
  accrual per city for a term, never above `CITY_ACCRUAL_CEILING` in total (defined in `mechanisms.md` §2, not here).
  ⚠️ **Coins are created only when a city actually pays out** (mint at payout), so an unspent
  entitlement inflates nothing.
  ⛔ **This line does NOT cover the Foundation (Mechanism 4, D-66 §15):** the Foundation's 3M a year is minted
  **unconditionally** at each year boundary, because the decay-to-cities mechanism needs a balance to take 0.5% of and
  a lazily-minted entitlement has none.
- **Demurrage (Mechanism 2):** every coin loses **0.5% a month, flat**, and the lost value goes
  to **the city its holder chooses**, settled whenever the coin next moves. **This creates no
  coins**; it moves them from holders to cities.
- ⭐ **The Foundation (Mechanism 4, D-66/D-67, 2026-10-08):** a **public account holding coins**, with a **1-of-1
  threshold signer set** (the founder as director for the lean MVP), which **mints 3,000,000 AGC at each year boundary** and
  **pays demurrage at the same flat 995/1000 per epoch as every holder**. That decay is split **equally across 300
  cities a month** (D-74; ⛔ **was 100 — the founder chose the knob to flatten the timing**), taken from a **permutation of
  all 28,414 cities frozen and hash-pinned before genesis** — ⛔ **no randomness, so no miner can aim it** — walked
  ⛔ **CIRCULARLY**, `(epoch × 300 + i) mod 28,414`, which gives every city its turn exactly once per **lap of 94.71
  months (7.89 years)** and returns to position 0 after exactly **14,207 months = 150 laps** (`gcd(28,414, 300) = 2`; `reference/phase1-math/tests/permutation.rs`).
  ⭐ **The permutation is DERIVED, never chosen (Story 8.1, D-66 §19):** `seed = SHA-256(TAG_CITY_PERMUTATION ‖ the bytes of
  Resources/city-zone-roster.csv)`, H-1 tag `AGC/v1/city-permutation`; draw `c` = first 8 bytes big-endian of
  `SHA-256(tag ‖ seed ‖ c as u64 BE)`, `c = 0,1,2…` — ⛔ **one counter for the whole shuffle, never reset between
  swaps, and a rejected draw still consumes its `c`**; `uniform(m)` by rejection: ⛔ `zone = ⌊(2^64 − 1) / m⌋ × m` exactly
  (not `2^64 − (2^64 mod m)`), take draws until one is `< zone`, return it `mod m`; Fisher–Yates over
  roster row indices `0..28,413` (file order after the header), `i` from 28,413 down to 1, `j = uniform(i+1)`,
  swap. Artifact: `reference/phase1-math/city_permutation.bin` (28,414 little-endian `u16`s) + `.sha256`, re-derived by
  `tests/permutation.rs` (the file is never trusted over the derivation). Code: `reference/phase1-math/src/permutation.rs`.
  The walk's normative statement and its constant `FOUNDATION_SPILL_CITIES` are `docs/mechanisms.md` §6.4.4 and §2.
  ⛔ **28,414 is not divisible by 300, so a non-circular walk would end with a short group of 214 cities paid MORE
  each**, breaking the equal split. ⭐ **At steady state (~51.39M AGC) an idle Foundation passes the entire 3M a year through to the cities; at most 3M a year is directable, and whatever the director does not pay out decays to the cities (D-205).** Its purpose is to fund work that propagates AGC, and in future to convene a UN-like council.
  ⚠️ **Its balance and every payment amount are PUBLIC** (that is what lets consensus compute the monthly spill at all);
  **recipients remain private.**
  📐 **Dated note, 2026-11-28 (Story 22.6, D-836) `[CANDIDATE]`:** not for a payee who gave the key of their address: the payment publishes the
  recipient's `pk`, and the address carries it, so whoever has the address can list those payments. With a key never
  shown with a name the payment names nobody by itself, but the note's later spend can be matched to it by `(owed, age)`
  (📐 *Story 24.7a, 2026-12-09: the age is private since the cutover, so the match runs on `owed` alone, weaker and not gone; `mechanisms.md` §4 item 3's note*),
  at once if made at age ≥ 1, or one payment later after a spend at age 0 that sends it on alone (`mechanisms.md` §8,
  its dated notes of 2026-11-28; Stories 22.12, 22.13).
  ⛔ **Paying a person (Story 8.5, `mechanisms.md` §6.6): every payment carries a public, mandatory, bounded purpose
  (`FOUNDATION_PURPOSE_MAX_BYTES`, defined in §2), counted in the fee. ⛔ I-2 / D-68, the director's obligation: the
  purpose names the WORK, never a person.** *"Lagos translation of the wallet guide"*, never *"paid <name> for the
  translation"*: a name here is in consensus state forever, an identity layer by the back door. ⚠️ Consensus cannot
  enforce prose, so no rule or test covers it; it is written here for the director to read.
- **The payout (Mechanism 3):** a city pays a person **for work, in stages**, approved by its
  the city's own signing key (D-45; ⛔ not judges). It can never pay more than it holds.

## 6. Fees

**Paid in AGC, to miners, charged per byte, with a cap on block size** (D-8, Jean's K-3). A fee
is taken from the note being spent, inside the proof. **Nothing is ever paid outside AGC.**
✅ The schedule is decided (**D-25, D-30, D-31**, 2026-09-27): **112 atomic units per byte** (0.000940 AGC for an 8,392 B payment; 0.000775 AGC at D-33's 6,920 B), and a block width that follows the median of recent blocks under a 2²⁹ B ceiling. [`fees.md`](fees.md).
A block above the median loses part of the **base** reward and keeps its fees whole. ⬜ Not yet a genesis constant: Jean's review is owed (`fees.md` §5, Q-C29).

## 7. Total supply — the ceiling on how many AGC can exist

⭐ **Rebuilt by Story 8.6 (2026-10-10) for THREE issuance streams:** the block reward, Mechanism 1's city payouts, and
⛔ **Mechanism 4's Foundation mint — 3,000,000 AGC a year (`mechanisms.md` §2), unconditional (D-66 §15), counted as N × 3,000,000 after N
years** (the 3,000,000 is defined in [`mechanisms.md`](mechanisms.md) §2; D-70: no pro-rata, no calendar; the genesis is the
first mint). The node exposes the exact figure as an accessor, `AgcChainState::foundation_cumulative_issuance` (⚠️ not yet
an RPC or a metric, so not operator-visible).

*Each total is the EXACT sum of the three streams, rounded once (2 decimals in §7, 1 in §8); the columns are rounded on their own (the Foundation's to the figure it is), so a total can differ by one in the last place from adding the printed columns. `[COMPUTED 2026-11-28 for D-843, Story 1.26; first computed 2026-11-13 for D-809's 229,836,200, Story 1.24]` from `block_reward` replayed per block, 236,732,605 AGC a year for the cities (`CITY_ACCRUAL_CEILING`, every roster city's own `agc_per_year` summed, `mechanisms.md` §2) for every year, the genesis schedule being the default of every term (D-208, `mechanisms.md` §3; D-104's sunset is replaced), and 3,000,000 a year for the Foundation.*

| year | created by the block reward (exact) | created through city payouts (at most) | **created by the Foundation (exact)** | **total, at most** |
|---|---|---|---|---|
| 1 | 2.17B | 0.24B | 0.003B | **2.41B** |
| 5 | 8.59B | 1.18B | 0.015B | **9.79B** |
| 10 | 13.18B | 2.37B | 0.03B | **15.58B** |
| 23 | 17.44B | 5.44B | 0.069B | **22.95B** |
| 50 | 21.69B | 11.84B | 0.15B | **33.68B** |
| 100 | 29.58B | 23.67B | 0.3B | **53.55B** |

⚠️ **Total issuance exceeds `MONEY_SUPPLY` BY DESIGN.** That constant bounds the **block-reward curve** only; it never
bounded total issuance (the city mints and the tail already pass it), and the Foundation's mint is a third stream that
**never enters `already_generated_coins`** (D-69), so the block reward with and without the Foundation is identical and
**R-23 — miners keep 100% — holds** (pinned by `block_reward_identical_without_foundation`). ⚠️ **The Foundation's
contribution is a RATE, 3,000,000 AGC a year forever, not a one-off.** *Issued* is not *held*: the Foundation's balance
decays outward to cities (converging to ~51,389,932 AGC), so a Foundation that never spends does not make its 3M vanish: what
decays becomes city entitlement (counters, not coins, D-45; minted to a worker only at payout, D-13). The issuance figure
never falls.

⚠️ **These columns say where coins were *created*, not who *holds* them.** A city deposit is minted
at the moment a city pays someone (§5), so those coins go straight to the worker and then
circulate; a city never holds them. What a treasury holds is its counters (demurrage and
entitlement in, payouts out) and depends on how much it spends, which this table does not model.
⛔ **A city's funds never decay — there is no demurrage on a treasury, at any rate, ever**
`[DECIDED 2026-10-04 — the founder]`. It is structural, not an exemption: a city holds no coins, so there is
nothing to charge. **A person's coins lose value if held; a city's funds do not** — the holder's loss
*is* the city's gain, and a gain that evaporated would not be a gain. `design.md` §5.2.
**The block-reward and Foundation columns are exact; the city column is a ceiling**, reached only if every city
pays out its full deposit every year until the sunset (D-208: the genesis schedule continues in every term, so the column keeps rising by 236.73M a year (`CITY_ACCRUAL_CEILING`, `mechanisms.md` §2, D-843; 229.84M under D-809; 289.1M under D-806); a Foundation decision can only lower or
redistribute it, never raise it above `CITY_ACCRUAL_CEILING`). **Growth is linear after year 23 and never geometric**, as the founder has
required since 2026-08-20. ⚠️ **Every total is `u128`:** the ceiling passes the `u64` range
(18.45B AGC) in year 14 counting cities (year 13 under D-806), year 30 for miners alone.

## 8. The long run — 1,000 years

`[COMPUTED 2026-09-18]` Same rule, cities at their ceiling. **From year 23, exactly 466M new AGC a
year forever: 158M to miners, up to 308M to cities.**
⛔ **AMENDED by D-68/D-69 (2026-10-08): with the Foundation (Mechanism 4) it is 469M a year — 158M miners, up to 308M
cities, 3M Foundation.** ⛔ **AMENDED by D-806 (2026-11-13): 450M a year — 158M miners, up to 289M cities, 3M Foundation.** ⛔ **AMENDED by D-809 (2026-11-13, landed with Story 1.24): about 391M a year (390.52M) — 157.68M miners, up to 229.84M cities, 3M Foundation.** ⛔ **AMENDED by D-843 (2026-11-28, landing with Story 1.26): about 397M a year (397.41M) — 157.68M miners, up to 236.73M cities (`CITY_ACCRUAL_CEILING`, `mechanisms.md` §2), 3M Foundation.** ⛔ **AMENDED by D-104 (2026-10-14): that holds on the default schedule, which is for ever (D-208 replaces the sunset of D-104 and D-207).** Mechanism 1 sunsets at
`DECISION_TERM_EPOCHS` and `CITY_ACCRUAL_CEILING` (defined in `mechanisms.md` §2), so **after a Foundation decision that stops accrual, new issuance would be ~160.68M a year — 157.68M miners
and 3M Foundation**, plus any entitlement accrued that a city has not yet paid out (it is still minted when paid, so
this column's ceiling already counts it); beyond that, a city's payouts beyond its entitlement are drawn from demurrage routed to it,
which creates no net supply.
✅ **The rows below are the DEFAULT (no Foundation decision ever), restored by D-208 (2026-10-22) after the sunset of D-104 and D-207 was replaced** from `block_reward` replayed per
block, the city column capped at its D-104 bound. ✅ **D-69, the founder: miners do NOT fund the Foundation — *"they keep their entire work"*.** The
Foundation's mint is a **separate stream** and ⛔ **never enters `already_generated_coins`**, so the block-reward curve
and **R-23** are untouched. ⚠️ **Total issuance therefore exceeds `MONEY_SUPPLY` by design**, because that constant
bounds the **block-reward curve**, not AGC's total issuance — already true of the city mints, now true of a third
stream. ✅ **The table below was rebuilt by Story 8.6 with the Foundation as its own column; its totals, shares and growth INCLUDE the Foundation's 3M a year** (every row re-computed 2026-11-28 for D-843's 236,732,605 a year, Story 1.26; year 50 is 35.1% through cities and 1.19% growth; computed 2026-11-13 for D-809's 229,836,200, Story 1.24, before).
✅ **NO pro-rata and NO calendar** (D-70, the founder: *"3M every year into foundation wallet"*, whichever is easiest to
implement): **3,000,000 AGC at genesis and at every twelfth epoch thereafter** — `epoch % 12 == 0`, a pure block count,
⛔ **one constant and no special case anywhere.**

| year | created by the block reward | created through city payouts (max) | created by the Foundation | **total supply (max)** | share created through cities | growth that year |
|---|---|---|---|---|---|---|
| 23 | 17.44B | 5.44B | 0.07B | **23.0B** | 24% | 1.76% |
| 50 | 21.69B | 11.84B | 0.15B | **33.7B** | 35% | 1.19% |
| 100 | 29.58B | 23.67B | 0.30B | **53.6B** | 44% | 0.75% |
| 200 | 45.35B | 47.35B | 0.60B | **93.3B** | 51% | 0.43% |
| 500 | 92.65B | 118.37B | 1.50B | **212.5B** | 56% | 0.19% |
| 1000 | 171.49B | 236.73B | 3.00B | **411.2B** | 58% | 0.10% |

- **Linear, never compounding.** The growth *rate* falls forever: on the default schedule, supply doubles in about 135 years from
  year 100, and in about 535 years from year 500.
- **On the default schedule the city share keeps rising: at most 44% of all AGC ever created entered through city payouts by year 100** (the city
  column is a ceiling, so every share in it is too). With no sunset (D-208) Mechanism 1 keeps accruing, so the share keeps rising towards about 60% (51% at year 200, 58% at year 1,000); a Foundation decision that lowered accrual would lower it. ⚠️ That is where
  coins *came from*, not where they *are*: city-minted coins go straight to the people paid and circulate from there.
- ⚠️ **Superseded figures (dated record):** under D-806 (2026-11-13, before D-809 landed with Story 1.24) the 28,536-city ceiling was 289,100,000 AGC a year: city column 0.29B / 2.89B / 28.91B / 57.82B / 144.55B / 289.10B at years 1 / 10 / 100 / 200 / 500 / 1,000, totals 2.46B / 16.10B / 58.8B / 103.8B / 238.7B / 463.6B, city shares 49% / 56% / 61% / 62% at years 100 / 200 / 500 / 1,000 (towards 64%), doubling in 130 years from year 100 and 530 from year 500, and 450M a year after year 23.
- ⚠️ **Superseded figures (dated record):** before D-806 (2026-11-13) the 34,100-city roster's ceiling was 307,896,000 AGC a year: city column 0.31B / 3.08B / 30.79B / 61.58B / 153.95B / 307.90B at years 1 / 10 / 100 / 200 / 500 / 1,000, totals 2.48B / 16.29B / 60.7B / 107.5B / 248.1B / 482.4B, city shares 51% / 57% / 62% / 64% at years 100 / 200 / 500 / 1,000, and 469M a year after year 23. Every figure below on this line and the next is of that earlier roster.
- ⚠️ **Superseded figures (dated record):** D-104 (2026-10-14) stopped the city column at year 100 (30.79B; totals 60.7B / 76.7B / 124.9B / 205.3B at years 100 / 200 / 500 / 1,000) and D-207 (2026-10-22) moved that to year 25 (7.70B; 37.6B / 53.6B / 101.9B / 182.2B). **D-208 replaced both the same decision cycle: there is no sunset, and these rows are the default.** A Foundation decision that lowered accrual would move the figures toward those earlier rows.
- ⚠️ **Superseded figures (dated record):** before D-104 this table ran the city column for ever — 61.58B / 153.95B / 307.90B
  through cities and totals of 107.5B / 248.1B / 482.4B at years 200 / 500 / 1,000; supply doubled in 130 years from year 100
  and in 530 years from year 500; and the city share rose "towards two thirds".
- **Miners' total passes the 18.4B `MONEY_SUPPLY` figure around year 30**, by design: as in
  Monero, the 300 AGC tail (600 at 120 s) continues past it forever. Monero's counter stops at the ceiling;
  AGC's counters are `u128` and keep counting.

### ⛔ Considered and rejected: pegging growth at 0.78% after year 100 (D-12) — a dated record

*Every figure in this subsection is PRE-Foundation (D-12, 2026-09-18): the peg was rejected on those figures. With the Foundation's 3M a year the baseline at year 1,000 was 482B, and with D-104's sunset it was 205.3B and with D-207's 182.2B; under D-208 it was 482B again, with D-806's roster 463.6B, and with D-809's ceiling it is 404.3B (§8); none changes the rejection.*

The founder asked what happens if total supply is pegged to grow **0.78% a year after year 100**, with
the extra above the cities' 308M going to miners. `[COMPUTED 2026-09-18]`

| | today's rules | 0.78% peg, extra to miners |
|---|---|---|
| supply at year 1,000 | **479B** | **65.7T (137×)** |
| supply doubles every | ever longer | **89 years, forever** |
| miners' reward per year at year 1,000 | 158M | **508B** |
| share of all AGC created through cities, at year 1,000 | **64%** | **0.5%** |

**Rejected by the founder, 2026-09-18: "keep today's rules."** A percentage peg compounds, and the
extra would move 0.78% of all value every year from every holder and every city treasury to
miners. **The currency built to fund cities would end up mostly issued to miners.** It is the
same family the founder rejected on principle on 2026-08-20 (*"compounding forever… is a reflection of
greed"*, `archive/eras/monero/architecture.md` §10.6). **Do not re-propose a percentage-of-supply issuance
without these numbers.**

## 9. What is frozen at genesis

`EMISSION_SPEED_FACTOR_PER_MINUTE = 22` · `MONEY_SUPPLY` · the 300 AGC tail · the 60-second
block target (D-805, Story 1.25; 600 AGC and 120 s before it) · the 28,414-city roster with each city's zone and frozen `agc_per_year` (D-808, D-809, landed with Story 1.24:
`Resources/city-zone-roster.csv`, sha256
`2e68c4d92a180771ba1e966f20e78688bf5b3e135184b0c2d5143fd34bf1b698`) · the demurrage rate
(995/1000 per epoch) and its `k` table (D-6: `reference/phase1-math/k_table.bin`, sha256
`dd653c0e9a1dfe21…`) · Mechanism 1's term length `DECISION_TERM_EPOCHS` and its ceiling `CITY_ACCRUAL_CEILING` (D-208; defined in `mechanisms.md` §2).
**Changing any of them after launch is a hard fork.**

## 10. Open

- ~~**Q-C4:** the fee schedule.~~ ✅ D-25/D-30/D-31.
- ~~**Q-C3:** whether merge-mining pins AGC's block timing to Monero's.~~ ✅ **closed by D-21:** it does not; the 120 s target is confirmed and nothing in this file changes (D-21 §5 notes what 122 s means for "262,800 blocks a year").
- ~~**Q-C1:** when founder checkpoints retire.~~ ✅ D-27/D-29. Longer under factor 22's slower early reward.
- ~~**Q-C8:** the justification for the zone amounts~~ ✅ **closed by D-13:** the amounts are final as set.
